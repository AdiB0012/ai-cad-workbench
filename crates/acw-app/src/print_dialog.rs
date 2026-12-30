//! The print dialog (F-807, F-810): a part or a build plate, sliced for the
//! printer, and handed to Bambu Connect when the user clicks Start.
//!
//! While the dialog is open the workbench has the part or the plate sliced
//! before anything else ([`crate::slicing`]), and keeps the sliced job with
//! the file that goes to the printer ([`Packed`]). The dialog shows that
//! job: its picture is drawn from the G-code in it, so what the user looks
//! at is what prints.
//!
//! `start_print` hands over the job that lies in the [`Tray`], and no other.
//! The workbench puts one there only while the dialog shows it and it is of
//! the model as it is now, so a change of the model takes it away
//! before anybody can start it.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use acw_checks::Status;
use acw_picture::{Of as Drawn, Plate, PlatePicture, Printed};
use acw_print::Target;
use acw_print::slice::{Feature, Job, Stretch};
use acw_tools::CommandPath;
use acw_tools::geometry::PlateNow;
use acw_tools::print_sender::{NotSent, PrintOf, PrintSender, Sent};
use acw_tools::tools::start_print::JOB_LEN;
use serde::Serialize;

use crate::checks::{ChecksState, PartChecksView};
use crate::outside::Programs;
use crate::settings::PrintingSettings;
use crate::slicing::{Done, NotSliced, SlicedView, Slicing, Subject, needs_support};

/// The vendor whose printers Bambu Connect sends to.
const BAMBU_LAB: &str = "Bambu Lab";

/// What the name of a job's file starts with. The app's process id and the
/// job's name follow.
pub const FILE: &str = "print-";

/// How the file of a sliced plate ends, as Bambu Connect asks for.
const EXTENSION: &str = "gcode.3mf";

/// A sliced job with the file that goes to the printer. The file is the
/// app's own and goes with the job.
#[derive(Debug, PartialEq)]
pub struct Packed {
    /// The first hex digits of the file's hash, so a job sliced again is
    /// another one.
    pub id: String,
    /// What the slicer warns of, by its own names for that.
    pub warnings: Vec<String>,
    /// The plate as it prints: a PNG file. `None` when it cannot be drawn.
    pub png: Option<Vec<u8>>,
    /// Whether the slicer laid a brim round a part.
    pub brim: bool,
    file: PathBuf,
}

impl Drop for Packed {
    fn drop(&mut self) {
        // One that stays is removed with those a crash left behind.
        let _ = std::fs::remove_file(&self.file);
    }
}

impl Packed {
    /// Packs what the slicer wrote for `job` in `folder`, for a printer of
    /// `target`, into a file in `cache`. The error is in English and names
    /// no path (NF-13).
    pub fn new(job: &Job, folder: &Path, target: &Target, cache: &Path) -> Result<Self, String> {
        let fresh = cache.join(format!("{FILE}{}", std::process::id()));
        let warnings = job.pack(folder, &fresh)?;
        let failed = |err: std::io::Error| {
            format!("the file with the plate was not written: {}", err.kind())
        };
        let mut id = acw_core::rebuild::sha256_hex(&std::fs::read(&fresh).map_err(failed)?);
        id.truncate(JOB_LEN);
        let file = cache.join(format!("{FILE}{}-{id}", std::process::id()));
        std::fs::rename(&fresh, &file).map_err(failed)?;
        let (png, brim) = picture(job, folder, target).unwrap_or_default();
        Ok(Self {
            id,
            warnings,
            png,
            brim,
            file,
        })
    }

    /// The file with `text` in it, in `folder`, for a slicer that a test
    /// stands in for.
    #[cfg(test)]
    pub fn stand_in(folder: &Path, text: &str) -> Arc<Self> {
        let mut id = acw_core::rebuild::sha256_hex(text.as_bytes());
        id.truncate(JOB_LEN);
        let file = folder.join(format!("{FILE}{id}"));
        std::fs::write(&file, text).unwrap();
        Arc::new(Self {
            id,
            warnings: vec!["bed_temperature_too_high_than_filament".into()],
            png: Some(text.as_bytes().to_vec()),
            brim: false,
            file,
        })
    }

    /// Whether its file is still there: somebody may have cleaned up.
    pub fn is_there(&self) -> bool {
        self.file.is_file()
    }
}

/// The plate as the G-code in `folder` prints it, and whether there is a
/// brim on it.
fn picture(job: &Job, folder: &Path, target: &Target) -> Option<(Option<Vec<u8>>, bool)> {
    let usable = &target.printer.usable;
    let corner = usable.corner_mm;
    let zones = usable.exclusion_zones.iter();
    let plate = Plate {
        corner_mm: corner,
        size_mm: [usable.x_mm, usable.y_mm],
        blocked_mm: zones
            .map(|zone| {
                [
                    [zone.x_min_mm + corner[0], zone.y_min_mm + corner[1]],
                    [zone.x_max_mm + corner[0], zone.y_max_mm + corner[1]],
                ]
            })
            .collect(),
    };
    // Once for its height, and once to draw it: a large job is not kept.
    let (mut top_mm, mut brim) = (0.0, false);
    job.stretches(folder, |line| {
        top_mm = f64::max(top_mm, line.top_mm);
        brim |= line.of == Feature::Brim;
    })
    .ok()?;
    let mut picture = PlatePicture::new(&plate, top_mm)?;
    job.stretches(folder, |line| picture.print(&drawn(line)))
        .ok()?;
    Some((picture.png(), brim))
}

fn drawn(line: Stretch) -> Printed {
    Printed {
        from: line.from,
        to: line.to,
        top_mm: line.top_mm,
        width_mm: line.width_mm,
        height_mm: line.height_mm,
        of: match line.of {
            Feature::Part => Drawn::Part,
            Feature::Support => Drawn::Support,
            Feature::Brim => Drawn::Brim,
        },
    }
}

/// Whether a part made for `target` goes to its printer through Bambu
/// Connect.
pub fn is_for_connect(target: &Target) -> bool {
    target.printer.vendor == BAMBU_LAB
}

/// Why nothing is printed now, whatever a slicer says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Held {
    /// The part or the plate is not there any more, or does not rebuild.
    Gone,
    /// The print checks of a part have not passed (F-900).
    NotChecked,
    /// Something on the plate lies where it cannot print.
    InTheWay,
    /// It is made for a printer of another maker.
    OtherPrinter,
}

/// Whether `of` can be printed as it is, by the `checks` of the parts and by
/// the build `plates`. `None` while a rebuild or a check of a part waits.
pub fn held(
    of: &PrintOf,
    checks: &[PartChecksView],
    plates: &[PlateNow],
) -> Option<Result<(), Held>> {
    let passed = |part: &str| {
        let Some(row) = checks.iter().find(|row| row.part == part) else {
            return Some(Err(Held::Gone));
        };
        match row.state {
            ChecksState::Checking => None,
            // An accepted warning counts as a note here.
            ChecksState::Checked
                if row.error.is_none()
                    && !matches!(row.worst, Some(Status::Warn | Status::Fail)) =>
            {
                Some(Ok(()))
            }
            ChecksState::Checked | ChecksState::Unchecked => Some(Err(Held::NotChecked)),
        }
    };
    let number = match of {
        PrintOf::Part(part) => return passed(part),
        PrintOf::Plate(number) => *number,
    };
    let Some(plate) = plates.iter().find(|plate| plate.number == number) else {
        return Some(Err(Held::Gone));
    };
    let mut waits = false;
    for piece in &plate.pieces {
        match passed(&piece.piece.part) {
            Some(Ok(())) => {}
            None => waits = true,
            held => return held,
        }
    }
    if waits {
        None
    } else if plate.is_printable() {
        Some(Ok(()))
    } else {
        Some(Err(Held::InTheWay))
    }
}

/// The dialog, as the window shows it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PrintDialogView {
    pub of: PrintOf,
    pub held: Option<Held>,
    /// Whether it is sliced with support, since a part needs some.
    pub supports: bool,
    /// The sliced job. While neither this nor `not_sliced` nor `held` is
    /// there, the dialog waits for the slicer.
    pub job: Option<JobView>,
    pub not_sliced: Option<NotSliced>,
}

impl PrintDialogView {
    fn new(of: PrintOf) -> Self {
        Self {
            of,
            held: None,
            supports: false,
            job: None,
            not_sliced: None,
        }
    }
}

/// The dialog for `of`, of the committed model in `path` with its `checks`
/// and its build `plates`. It has what is still to be sliced done, and lays
/// the job on the tray, or takes the old one off.
pub fn follow(
    of: PrintOf,
    path: &mut CommandPath,
    checks: &[PartChecksView],
    plates: &[PlateNow],
    printing: &PrintingSettings,
    slicing: &mut Slicing,
    tray: &Tray,
) -> PrintDialogView {
    tray.put(None);
    let mut view = PrintDialogView::new(of);
    match held(&view.of, checks, plates) {
        None => return view,
        Some(Err(held)) => {
            view.held = Some(held);
            return view;
        }
        Some(Ok(())) => {}
    }
    let to_slice = match &view.of {
        PrintOf::Part(part) => path.to_slice(part).map(|to_slice| {
            let row = checks.iter().find(|row| &row.part == part);
            (to_slice, row.is_some_and(needs_support))
        }),
        PrintOf::Plate(number) => {
            let ready = path.plate_to_slice(*number);
            ready.map(|ready| (ready.plate, ready.supports))
        }
    };
    let Some((to_slice, supports)) = to_slice else {
        return view;
    };
    if !is_for_connect(&to_slice.target) {
        view.held = Some(Held::OtherPrinter);
        return view;
    }
    view.supports = supports;
    let material = to_slice.target.material.id.clone();
    let subject = match &view.of {
        PrintOf::Part(part) => Subject::Part(part.clone()),
        PrintOf::Plate(number) => Subject::Plate(*number),
    };
    match slicing.follow_print(subject, to_slice, supports) {
        None => {}
        Some(Err(why)) => view.not_sliced = Some(why),
        Some(Ok(done)) => {
            view.job = done.packed.as_ref().map(|packed| JobView {
                id: packed.id.clone(),
                sliced: SlicedView {
                    cost: printing.cost(&material, done.sliced.grams),
                    sliced: done.sliced.clone(),
                    profile: done.profile.clone(),
                },
                warnings: packed.warnings.clone(),
                brim: packed.brim,
            });
            tray.put(Some((view.of.clone(), done)));
        }
    }
    view
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct JobView {
    /// The name `start_print` and the picture take.
    pub id: String,
    #[serde(flatten)]
    pub sliced: SlicedView,
    /// What the slicer warns of, by its own names for that.
    pub warnings: Vec<String>,
    /// Whether the slicer laid a brim round a part.
    pub brim: bool,
}

/// The job that Start hands over now. The workbench puts it there, and the
/// open project's command path takes it from there.
#[derive(Debug, Clone, Default)]
pub struct Tray(Arc<Mutex<Option<(PrintOf, Done)>>>);

impl Tray {
    pub fn put(&self, job: Option<(PrintOf, Done)>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = job;
    }

    /// The job `id`, while the dialog shows it.
    pub fn job(&self, id: &str) -> Option<(PrintOf, Done)> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .filter(|(_, job)| job.packed.as_ref().is_some_and(|packed| packed.id == id))
    }
}

/// Hands the job in the tray to Bambu Connect, for the project in `root`.
#[derive(Debug, Clone)]
pub struct ProjectPrints {
    root: PathBuf,
    programs: Programs,
    tray: Tray,
}

impl ProjectPrints {
    pub fn new(root: &Path, programs: Programs, tray: Tray) -> Self {
        Self {
            root: root.to_owned(),
            programs,
            tray,
        }
    }
}

impl PrintSender for ProjectPrints {
    fn send(&self, of: &PrintOf, job: &str, stem: &str, name: &str) -> Result<Sent, NotSent> {
        let shown = self.tray.job(job).filter(|(shown, _)| shown == of);
        let (_, job) = shown.ok_or(NotSent::NotShown)?;
        let packed = job.packed.ok_or(NotSent::NotShown)?;
        let exports = crate::geometry::exports_dir(&self.root)
            .map_err(|err| NotSent::NotWritten(err.message.clone()))?;
        let (file, bytes) = crate::geometry::place_export(&packed.file, &exports, stem, EXTENSION)
            .map_err(|err| NotSent::NotWritten(err.kind().to_string()))?;
        let there = std::path::absolute(exports.join(&file))
            .map_err(|err| NotSent::NotWritten(err.kind().to_string()))?;
        Ok(Sent {
            file: format!("{}/{file}", acw_store::layout::EXPORTS),
            bytes,
            to: self.programs.send(&there, name),
            printer: job.profile.printer.clone(),
            filament: job.profile.filament.clone(),
            time_s: job.sliced.time_s,
            grams: job.sliced.grams,
        })
    }
}

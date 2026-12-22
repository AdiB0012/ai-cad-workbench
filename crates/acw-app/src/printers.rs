//! Settings > Printers and calibration: the printers (F-500, F-801).
//!
//! The printers are the built-in profiles and the ones the user imported
//! from OrcaSlicer or PrusaSlicer. The library database (`acw-store`) keeps
//! the imported ones, and `acw-print` decides what a row means. The window
//! never sends a profile: it names a slicer's preset, and the core reads
//! that preset from the slicer's own files again and keeps what it gives.
//!
//! One printer is the default: new projects start with it as their
//! manufacturing target. The app's settings keep its id.

use std::sync::{Mutex, OnceLock, PoisonError};

use acw_print::slicer::{self, Places, Problem, Refusal, Scan};
use acw_print::{Entry, Origin, PrinterProfile, Slicer};
use acw_store::{Library, PrinterRow};
use serde::Serialize;

use crate::workbench::Failure;

/// The printer a new project is made for until the user picks another: the
/// one in the spec's own example of a target (section 4.8), and the
/// owner's own printer (section 11).
pub const DEFAULT_PRINTER: &str = "bambu-lab-p1s";

/// Where the slicers' settings are looked for: in the user's own folders,
/// or where a test put them.
#[derive(Debug, Default)]
pub struct Slicers {
    places: Mutex<Option<Places>>,
}

impl Slicers {
    /// Looks in `places` from now on.
    pub fn set(&self, places: Places) {
        *self.places.lock().unwrap_or_else(PoisonError::into_inner) = Some(places);
    }

    /// The places set, or the ones `system` names.
    pub fn places(&self, system: impl FnOnce() -> Places) -> Places {
        self.places
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .unwrap_or_else(system)
    }
}

/// An installed slicer as the import shows it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SlicerView {
    pub slicer: Slicer,
    /// Its own name, such as `OrcaSlicer`.
    pub name: &'static str,
    pub presets: Vec<PresetView>,
    /// Files that could not be read, so a printer may be missing.
    pub problems: Vec<Problem>,
}

/// One printer preset of a slicer. It has either a profile or a refusal.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PresetView {
    /// The preset's name in the slicer, which the import takes.
    pub preset: String,
    /// Whether the user saved it; if not, it came with the slicer.
    pub own: bool,
    pub vendor: String,
    /// The profile an import would keep.
    pub profile: Option<PrinterProfile>,
    /// Why it cannot be imported.
    pub refusal: Option<Refusal>,
}

impl From<Scan> for SlicerView {
    fn from(scan: Scan) -> Self {
        Self {
            slicer: scan.slicer,
            name: scan.slicer.name(),
            presets: scan
                .presets
                .into_iter()
                .map(|found| {
                    let (profile, refusal) = match found.printer {
                        Ok(profile) => (Some(profile), None),
                        Err(refusal) => (None, Some(refusal)),
                    };
                    PresetView {
                        preset: found.preset,
                        own: found.own,
                        vendor: found.vendor,
                        profile,
                        refusal,
                    }
                })
                .collect(),
            problems: scan.problems,
        }
    }
}

/// The installed slicers and their printer presets. It reads many files,
/// so it runs on a blocking thread.
pub fn scan(places: &Places) -> Vec<SlicerView> {
    Slicer::ALL
        .into_iter()
        .filter_map(|slicer| slicer::scan(slicer, places))
        .map(SlicerView::from)
        .collect()
}

/// The profile of one preset, read from the slicer's files. It runs on a
/// blocking thread, as [`scan`] does.
pub fn read(places: &Places, slicer: Slicer, preset: &str) -> Result<PrinterProfile, Failure> {
    let name = slicer.name();
    let scan = slicer::scan(slicer, places)
        .ok_or_else(|| Failure::new("slicer_missing", format!("{name} is not installed")))?;
    let found = scan.preset(preset).ok_or_else(|| {
        Failure::new(
            "preset_missing",
            format!("{name} has no printer preset named {preset:?}"),
        )
    })?;
    found
        .printer
        .clone()
        .map_err(|why| Failure::new("preset_refused", format!("{preset}: {why}")))
}

/// The printers slice.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PrintersView {
    /// The built-in printers, then the imported ones, by name.
    pub printers: Vec<PrinterView>,
    /// The id of the printer new projects start with.
    pub default: String,
    /// Whether the library database is open and its rows can be read, so an
    /// import can be kept.
    pub editable: bool,
    /// Why the library database could not be opened or read, until it can.
    /// The built-in printers show all the same.
    pub error: Option<Failure>,
}

impl Default for PrintersView {
    /// The built-in printers before the library opens: what a new workbench
    /// shows. They are read once.
    fn default() -> Self {
        static BUILT_IN: OnceLock<PrintersView> = OnceLock::new();
        BUILT_IN.get_or_init(|| Printers::new().view(None)).clone()
    }
}

/// One printer.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PrinterView {
    pub id: String,
    pub origin: Origin,
    /// Its profile; `None` when the library's row cannot be read.
    pub profile: Option<PrinterProfile>,
    /// Why the library's row cannot be read.
    pub error: Option<String>,
}

/// The printers, as the built-in data and the library's rows last gave
/// them. The library itself belongs to [`crate::materials::Materials`], so
/// the app holds one connection to it.
#[derive(Debug)]
pub struct Printers {
    entries: Vec<Entry>,
    /// Whether the library's rows are in the list.
    loaded: bool,
    /// Why they are not.
    error: Option<Failure>,
}

impl Default for Printers {
    fn default() -> Self {
        Self::new()
    }
}

impl Printers {
    /// The built-in printers alone, until the library is open.
    pub fn new() -> Self {
        let mut printers = Self {
            entries: Vec::new(),
            loaded: false,
            error: None,
        };
        printers.take(&[]);
        printers
    }

    /// Reads the list again from the library, or notes why it is not open.
    pub fn load(&mut self, library: Result<&Library, &str>) {
        let rows = match library {
            Ok(library) => library.printers().map_err(Failure::from),
            Err(why) => Err(Failure::new(
                "library",
                format!("the imported printers cannot be read: {why}"),
            )),
        };
        self.loaded = rows.is_ok();
        self.error = rows.as_ref().err().cloned();
        self.take(&rows.unwrap_or_default());
    }

    fn take(&mut self, rows: &[PrinterRow]) {
        match acw_print::printers(rows.iter().map(|r| (r.id.as_str(), r.toml.as_str()))) {
            Ok(entries) => self.entries = entries,
            Err(err) => {
                // A built-in profile that does not read is a broken build,
                // which the tests rule out.
                self.entries = Vec::new();
                self.loaded = false;
                self.error = Some(invalid(err));
            }
        }
    }

    /// The slice. `default` is the id the settings hold.
    pub fn view(&self, default: Option<&str>) -> PrintersView {
        PrintersView {
            printers: self
                .entries
                .iter()
                .map(|e| PrinterView {
                    id: e.id.clone(),
                    origin: e.origin,
                    profile: e.printer.as_ref().ok().cloned(),
                    error: e.printer.as_ref().err().map(ToString::to_string),
                })
                .collect(),
            default: self.default_id(default).to_string(),
            editable: self.loaded,
            error: self.error.clone(),
        }
    }

    /// The printer with this id, if there is one that can be read.
    pub fn get(&self, id: &str) -> Option<&PrinterProfile> {
        self.entries
            .iter()
            .find(|e| e.id == id)
            .and_then(|e| e.printer.as_ref().ok())
    }

    /// The id of the printer new projects start with: the one the settings
    /// name, or [`DEFAULT_PRINTER`] when they name none that can be read.
    pub fn default_id<'a>(&'a self, setting: Option<&str>) -> &'a str {
        setting
            .and_then(|id| self.get(id))
            .map_or(DEFAULT_PRINTER, |p| p.id.as_str())
    }

    /// Every printer whose profile can be read: the ones a target can take
    /// (F-800).
    pub fn readable(&self) -> Vec<PrinterProfile> {
        self.entries
            .iter()
            .filter_map(|e| e.printer.as_ref().ok().cloned())
            .collect()
    }

    /// Keeps a profile read from a slicer, and answers its id. A preset
    /// imported before keeps its id, so its calibrated fit tables stay with
    /// it; its values are the ones the slicer has now.
    pub fn import(
        &mut self,
        library: &Library,
        mut profile: PrinterProfile,
    ) -> Result<String, Failure> {
        self.ready_to_write(library)?;
        let before = self.entries.iter().find(|e| {
            let printer = e.printer.as_ref().ok();
            profile.imported.is_some() && printer.is_some_and(|p| p.imported == profile.imported)
        });
        // NF-12: a new id names the slicer, never the preset: targets'
        // names and fit sources quote it where no mark goes with it.
        let slicer = profile.imported.as_ref().map_or("", |i| i.slicer.name());
        profile.id = match before {
            Some(entry) => entry.id.clone(),
            None => acw_rules::edit::new_id_or(slicer, "printer", |id| {
                self.entries.iter().any(|e| e.id == id)
            }),
        };
        profile.validate().map_err(invalid)?;
        library.save_printer(&PrinterRow {
            id: profile.id.clone(),
            toml: profile.to_toml().map_err(invalid)?,
        })?;
        self.load(Ok(library));
        Ok(profile.id)
    }

    /// Removes an imported printer and its calibrated fit tables.
    pub fn remove(&mut self, library: &Library, id: &str) -> Result<(), Failure> {
        self.ready_to_write(library)?;
        let entry = self.entries.iter().find(|e| e.id == id);
        match entry.map(|e| e.origin) {
            None => return Err(unknown(id)),
            Some(Origin::BuiltIn) => {
                return Err(Failure::new(
                    "printer_builtin",
                    format!("{id} is a built-in printer"),
                ));
            }
            Some(Origin::Imported) => {}
        }
        library.remove_printer(id)?;
        self.load(Ok(library));
        Ok(())
    }

    /// Makes sure the list shows every row before a change, as for
    /// materials: a change made while the rows could not be read could
    /// overwrite one the user does not see.
    fn ready_to_write(&mut self, library: &Library) -> Result<(), Failure> {
        if !self.loaded {
            self.load(Ok(library));
        }
        match &self.error {
            Some(why) => Err(unavailable(&why.detail)),
            None => Ok(()),
        }
    }
}

/// The library database cannot keep a printer.
pub fn unavailable(why: &str) -> Failure {
    Failure::new(
        "library_unavailable",
        format!("the library database cannot keep printers: {why}"),
    )
}

/// No printer has this id.
pub fn unknown(id: &str) -> Failure {
    Failure::new("printer_unknown", format!("no printer has the id {id:?}"))
}

fn invalid(err: acw_print::Error) -> Failure {
    Failure::new("printer_invalid", err.to_string())
}

#[cfg(test)]
pub(crate) mod tests {
    use acw_print::{Imported, NozzleMaterial, builtin_ids, builtin_profile};

    use super::*;

    /// A profile as a slicer's preset gives it, which falls back to the
    /// P1S's default fits.
    pub(crate) fn from_slicer(preset: &str) -> PrinterProfile {
        let mut p = builtin_profile("bambu-lab-p1s").unwrap().unwrap();
        p.name = preset.into();
        p.id = "user-any".into();
        p.fit_printer = Some("bambu-lab-p1s".into());
        p.imported = Some(Imported {
            slicer: Slicer::PrusaSlicer,
            preset: preset.into(),
        });
        p.enclosure = None;
        p.build_volume.cite.clear();
        p.usable.cite.clear();
        p.usable.exclusion_zones.clear();
        p.nozzles.truncate(1);
        p.nozzles[0].cite.clear();
        p.plates.truncate(1);
        p.plates[0].cite.clear();
        p.print_defaults.clear();
        p.sources.clear();
        p
    }

    fn open() -> (Printers, Library) {
        let library = Library::in_memory().unwrap();
        let mut printers = Printers::new();
        printers.load(Ok(&library));
        (printers, library)
    }

    #[test]
    fn presets_of_one_name_from_two_slicers_are_two_printers() {
        let (mut printers, library) = open();
        let prusa = from_slicer("Mine");
        let mut orca = prusa.clone();
        orca.imported.as_mut().unwrap().slicer = Slicer::OrcaSlicer;
        assert_eq!(
            printers.import(&library, prusa.clone()).unwrap(),
            "user-prusaslicer"
        );
        // NF-12: the id names the slicer, never the preset.
        assert_eq!(printers.import(&library, orca).unwrap(), "user-orcaslicer");
        let other = from_slicer("Other");
        assert_eq!(
            printers.import(&library, other).unwrap(),
            "user-prusaslicer-2"
        );
        let mut changed = prusa;
        changed.nozzles[0].material = NozzleMaterial::Brass;
        assert_eq!(
            printers.import(&library, changed).unwrap(),
            "user-prusaslicer"
        );
        assert_eq!(library.printers().unwrap().len(), 3);
        assert_eq!(
            printers.get("user-prusaslicer").unwrap().nozzles[0].material,
            NozzleMaterial::Brass
        );
    }

    #[test]
    fn a_built_in_profile_is_never_kept_as_an_import() {
        let (mut printers, library) = open();
        let shipped = builtin_profile("bambu-lab-p1s").unwrap().unwrap();
        let err = printers.import(&library, shipped).unwrap_err();
        assert_eq!(err.code, "printer_invalid");
        assert!(library.printers().unwrap().is_empty());
    }

    #[test]
    fn a_row_that_cannot_be_read_shows_why_and_can_be_removed() {
        let (mut printers, library) = open();
        let row = |toml: &str| PrinterRow {
            id: "user-prusaslicer".into(),
            toml: toml.into(),
        };
        library.save_printer(&row("schema_version = 9")).unwrap();
        printers.load(Ok(&library));
        let view = printers.view(Some("user-prusaslicer"));
        let mine = view.printers.last().unwrap();
        assert_eq!(
            (mine.id.as_str(), &mine.profile),
            ("user-prusaslicer", &None)
        );
        assert!(mine.error.is_some());
        // It is no printer to start a project with.
        assert_eq!(view.default, DEFAULT_PRINTER);
        // The same preset imported again gets an id of its own.
        let id = printers.import(&library, from_slicer("Mine")).unwrap();
        assert_eq!(id, "user-prusaslicer-2");
        printers.remove(&library, "user-prusaslicer").unwrap();
        let ids: Vec<String> = printers
            .view(None)
            .printers
            .into_iter()
            .map(|p| p.id)
            .collect();
        let mut expected: Vec<&str> = builtin_ids().collect();
        expected.push("user-prusaslicer-2");
        assert_eq!(ids, expected);
    }

    /// The review of PR 97: a printer imported before names were cleaned
    /// reads clean, and importing its preset again keeps its id, and so
    /// its calibrations.
    #[test]
    fn an_older_import_with_a_long_name_reads_clean_and_keeps_its_id() {
        let (mut printers, library) = open();
        let raw = format!("Mine  Workshop\t{}", "x".repeat(80));
        let mut old = from_slicer(&raw);
        old.id = "user-mine-workshop".into();
        library
            .save_printer(&PrinterRow {
                id: old.id.clone(),
                toml: old.to_toml().unwrap(),
            })
            .unwrap();
        printers.load(Ok(&library));
        let shown = printers.get("user-mine-workshop").unwrap();
        assert!(shown.name.starts_with("Mine Workshop x"), "{}", shown.name);
        assert_eq!(shown.name.chars().count(), 64);
        // The import cleans the slicer's name, as convert.rs does.
        let mut again = from_slicer(&raw);
        again.name = acw_print::profile::imported_label(&raw);
        assert_eq!(
            printers.import(&library, again).unwrap(),
            "user-mine-workshop"
        );
        assert_eq!(library.printers().unwrap().len(), 1);
    }
}

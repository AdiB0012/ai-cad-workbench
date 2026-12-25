//! The printer presets of an installed slicer (F-500).
//!
//! OrcaSlicer and PrusaSlicer keep their presets in the user's own settings
//! folder. [`scan`] reads that folder and lists the printers the user has
//! there: the presets the user saved, and the slicer's own presets for the
//! printers the user added in it. Each comes with the profile an import
//! gives, or with why the preset cannot become one. Nothing is written, and
//! the slicer itself never runs: its files are read as data (NF-25).
//!
//! - [`orca`]: OrcaSlicer's presets, as JSON files.
//! - [`cache`]: the binary file OrcaSlicer 2.5 and later keep a vendor's
//!   presets in.
//! - [`prusa`]: PrusaSlicer's presets, as INI files.
//! - [`presets`]: how a preset takes settings from its parents.
//! - [`convert`]: a preset's settings as a printer profile.
//!
//! One preset gives one profile. Its values are the preset's, so a printer
//! the slicer lists once per nozzle size is imported once per nozzle size.

pub(crate) mod cache;
mod convert;
pub(crate) mod orca;
pub(crate) mod presets;
pub(crate) mod prusa;

use std::collections::BTreeSet;
use std::fmt;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::profile::{PrinterProfile, Slicer};
use presets::{Bundle, Resolver};

/// The largest preset file that is read. The largest one OrcaSlicer 2.5
/// ships is under 3 MB.
const MAX_FILE_BYTES: u64 = 32 * 1024 * 1024;

/// The folders of the user's account a slicer keeps its settings under.
#[derive(Debug, Clone, Default)]
pub struct Places {
    /// The system's folder for app settings: `%APPDATA%` on Windows,
    /// `~/.config` on Linux.
    pub config: Option<PathBuf>,
    /// The home folder, where Linux keeps the settings of a slicer
    /// installed as a Flatpak.
    pub home: Option<PathBuf>,
}

/// What one installed slicer has.
#[derive(Debug, Clone, PartialEq)]
pub struct Scan {
    pub slicer: Slicer,
    /// The presets the user saved, by name, then the slicer's own ones for
    /// the printers the user added, by vendor and name.
    pub presets: Vec<Found>,
    /// Files that could not be read, so a printer may be missing.
    pub problems: Vec<Problem>,
}

/// One printer preset of a slicer.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    /// The preset's name in the slicer.
    pub preset: String,
    /// Whether the user saved it; if not, it came with the slicer.
    pub own: bool,
    pub vendor: String,
    /// The profile an import gives, whose id is only a suggestion, or why
    /// there is none.
    pub printer: Result<PrinterProfile, Refusal>,
}

/// A file of the slicer's that could not be read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Problem {
    /// The file, from the slicer's settings folder.
    pub file: String,
    pub detail: String,
}

/// Why a preset cannot become a printer profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Refusal {
    /// It prints with resin, not filament.
    Resin,
    /// Its bed is not a rectangle along X and Y, such as a delta
    /// printer's round one. The size and fit checks need a rectangle.
    BedShape,
    /// It builds on a preset the slicer does not have.
    MissingParent { parent: String },
    /// Its settings do not read, or make no printer.
    Unreadable { detail: String },
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Resin => write!(f, "it prints with resin"),
            Self::BedShape => write!(f, "its bed is not a rectangle"),
            Self::MissingParent { parent } => {
                write!(f, "it builds on the preset {parent:?}, which is not there")
            }
            Self::Unreadable { detail } => write!(f, "{detail}"),
        }
    }
}

impl Scan {
    /// The preset with this name. The user's own one comes first.
    pub fn preset(&self, name: &str) -> Option<&Found> {
        self.presets.iter().find(|p| p.preset == name)
    }
}

impl Slicer {
    /// Every slicer the app imports from.
    pub const ALL: [Self; 2] = [Self::OrcaSlicer, Self::PrusaSlicer];

    /// The file every installed copy keeps in its settings folder.
    fn settings_file(self) -> &'static str {
        match self {
            Self::OrcaSlicer => "OrcaSlicer.conf",
            Self::PrusaSlicer => "PrusaSlicer.ini",
        }
    }

    /// Where the slicer may keep its settings: the system's folder, then
    /// the ones its Flatpak uses.
    fn folders(self, places: &Places) -> Vec<PathBuf> {
        let flatpaks: &[&str] = match self {
            Self::OrcaSlicer => &[
                "com.orcaslicer.OrcaSlicer",
                "io.github.softfever.OrcaSlicer",
            ],
            Self::PrusaSlicer => &["com.prusa3d.PrusaSlicer"],
        };
        let native = places.config.iter().map(|c| c.join(self.name()));
        native
            .chain(places.of_flatpaks(flatpaks, self.name()))
            .collect()
    }
}

impl Places {
    /// Where each of the Flatpak `apps` keeps the settings folder `name`.
    pub(crate) fn of_flatpaks(&self, apps: &[&str], name: &str) -> Vec<PathBuf> {
        let folder = |home: &PathBuf, app: &&str| {
            let config = home.join(".var/app").join(app).join("config");
            config.join(name)
        };
        self.home
            .iter()
            .flat_map(|home| apps.iter().map(move |app| folder(home, app)))
            .collect()
    }
}

/// The printer presets of the installed `slicer`, or None if none of its
/// settings folders is there. It reads many files, so it never runs on the
/// async runtime.
pub fn scan(slicer: Slicer, places: &Places) -> Option<Scan> {
    let folder = slicer
        .folders(places)
        .into_iter()
        .find(|folder| folder.join(slicer.settings_file()).is_file())?;
    Some(scan_folder(slicer, &folder))
}

/// The printer presets in the slicer's settings `folder`.
fn scan_folder(slicer: Slicer, folder: &Path) -> Scan {
    let mut files = Files {
        root: folder,
        problems: Vec::new(),
    };
    let mut presets = match slicer {
        Slicer::OrcaSlicer => orca::presets(&mut files),
        Slicer::PrusaSlicer => prusa::presets(&mut files),
    };
    // An import names its preset, so each name is listed once: the user's
    // own preset, as the slicers do.
    let mut names = BTreeSet::new();
    presets.retain(|p| names.insert(p.preset.clone()));
    Scan {
        slicer,
        presets,
        problems: files.problems,
    }
}

/// The printers the user added in the slicer: the vendor's id, the model and
/// the nozzle size, which the slicers call the variant.
type Models = BTreeSet<(String, String, String)>;

/// The vendors' own presets for the printers the user added. The slicers
/// ship hundreds more, which they do not show either.
fn added_presets(
    files: &mut Files<'_>,
    slicer: Slicer,
    vendors: &[Bundle],
    models: &Models,
) -> Vec<Found> {
    let mut found = Vec::new();
    let mut resolver = Resolver::new(vendors, None);
    for bundle in vendors {
        if !models.iter().any(|(vendor, ..)| *vendor == bundle.id) {
            continue;
        }
        for preset in bundle.presets().iter().filter(|p| p.selectable) {
            // A preset that does not resolve may still say which printer it
            // is for, so the user learns why it cannot be imported.
            let model = resolver.text(preset, bundle, |s| s.model.as_ref());
            let variant = resolver.text(preset, bundle, |s| s.variant.as_ref());
            let (Some(model), Some(variant)) = (model, variant) else {
                // It may be one of the user's, so its file is named.
                if let Err(refusal) = resolver.settings(preset, bundle) {
                    files.problem(&bundle.file, format!("{}: {refusal}", preset.name));
                }
                continue;
            };
            if models.contains(&(bundle.id.clone(), model.clone(), variant.clone())) {
                let printer = resolver.settings(preset, bundle).and_then(|settings| {
                    convert::printer(slicer, &preset.name, &bundle.vendor, &settings)
                });
                found.push(Found {
                    preset: preset.name.clone(),
                    own: false,
                    vendor: bundle.vendor.clone(),
                    printer,
                });
            }
        }
    }
    found
}

/// Reads files of a slicer's settings folder, and keeps what went wrong.
struct Files<'a> {
    root: &'a Path,
    problems: Vec<Problem>,
}

impl Files<'_> {
    /// Notes that `path` could not be read.
    fn problem(&mut self, path: &Path, detail: impl Into<String>) {
        let file = path.strip_prefix(self.root).unwrap_or(path);
        self.problems.push(Problem {
            file: file.display().to_string(),
            detail: detail.into(),
        });
    }

    /// The files in `folder` whose name ends in `.extension`, by name. A
    /// folder that is not there has none.
    fn list(&mut self, folder: &Path, extension: &str) -> Vec<PathBuf> {
        let entries = match std::fs::read_dir(folder) {
            Ok(entries) => entries,
            Err(err) => {
                if err.kind() != std::io::ErrorKind::NotFound {
                    self.problem(folder, err.to_string());
                }
                return Vec::new();
            }
        };
        let mut paths: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|e| e == extension) && path.is_file())
            .collect();
        paths.sort();
        paths
    }

    /// The text of a file, or None after noting why it does not read.
    fn text(&mut self, path: &Path) -> Option<String> {
        match read_text(path) {
            Ok(text) => Some(text),
            Err(detail) => {
                self.problem(path, detail);
                None
            }
        }
    }
}

pub(crate) fn read_bytes(path: &Path) -> Result<Vec<u8>, String> {
    let file = std::fs::File::open(path).map_err(|err| err.to_string())?;
    let mut bytes = Vec::new();
    file.take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|err| err.to_string())?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(format!("the file is larger than {MAX_FILE_BYTES} bytes"));
    }
    Ok(bytes)
}

/// A file's text, without the mark some editors put first.
pub(crate) fn read_text(path: &Path) -> Result<String, String> {
    let text = String::from_utf8(read_bytes(path)?)
        .map_err(|_| "the file is not UTF-8 text".to_string())?;
    Ok(match text.strip_prefix('\u{feff}') {
        Some(rest) => rest.to_string(),
        None => text,
    })
}

/// A file's name without its extension: the preset's or vendor's name.
pub(crate) fn stem(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_in_the_systems_folder_first_then_in_the_flatpaks() {
        let places = Places {
            config: Some("/c".into()),
            home: Some("/h".into()),
        };
        let folders = |slicer: Slicer| -> Vec<String> {
            let folders = slicer.folders(&places);
            // The separator is `\` on Windows.
            let slashes = |p: PathBuf| p.display().to_string().replace('\\', "/");
            folders.into_iter().map(slashes).collect()
        };
        assert_eq!(
            folders(Slicer::OrcaSlicer),
            [
                "/c/OrcaSlicer",
                "/h/.var/app/com.orcaslicer.OrcaSlicer/config/OrcaSlicer",
                "/h/.var/app/io.github.softfever.OrcaSlicer/config/OrcaSlicer",
            ]
        );
        assert_eq!(
            folders(Slicer::PrusaSlicer),
            [
                "/c/PrusaSlicer",
                "/h/.var/app/com.prusa3d.PrusaSlicer/config/PrusaSlicer",
            ]
        );
        assert!(Slicer::OrcaSlicer.folders(&Places::default()).is_empty());
    }

    #[test]
    fn a_slicer_that_is_not_installed_gives_no_scan() {
        let folder = tempfile::tempdir().unwrap();
        let places = Places {
            config: Some(folder.path().into()),
            home: Some(folder.path().join("home")),
        };
        for slicer in Slicer::ALL {
            assert_eq!(scan(slicer, &places), None);
        }
        // An empty folder is not an installed slicer either.
        std::fs::create_dir(folder.path().join("OrcaSlicer")).unwrap();
        assert_eq!(scan(Slicer::OrcaSlicer, &places), None);
    }

    #[test]
    fn finds_a_flatpaks_settings() {
        let folder = tempfile::tempdir().unwrap();
        let config = folder
            .path()
            .join(".var/app/com.prusa3d.PrusaSlicer/config/PrusaSlicer");
        std::fs::create_dir_all(&config).unwrap();
        std::fs::write(config.join("PrusaSlicer.ini"), "").unwrap();
        let places = Places {
            config: None,
            home: Some(folder.path().into()),
        };
        let found = scan(Slicer::PrusaSlicer, &places).unwrap();
        assert_eq!(found.slicer, Slicer::PrusaSlicer);
        assert_eq!((found.presets, found.problems), (vec![], vec![]));
    }

    #[test]
    fn a_problem_names_the_file_from_the_settings_folder() {
        let folder = tempfile::tempdir().unwrap();
        let mut files = Files {
            root: folder.path(),
            problems: Vec::new(),
        };
        let bad = folder.path().join("bad.json");
        std::fs::write(&bad, [0xff, 0xfe]).unwrap();
        assert_eq!(files.text(&bad), None);
        assert_eq!(files.text(&folder.path().join("none.json")), None);
        assert!(files.list(&folder.path().join("none"), "json").is_empty());
        assert_eq!(files.problems.len(), 2, "a missing folder is no problem");
        assert_eq!(files.problems[0].file, "bad.json");
        assert!(files.problems[0].detail.contains("UTF-8"));

        std::fs::write(&bad, "\u{feff}{}").unwrap();
        assert_eq!(files.text(&bad).as_deref(), Some("{}"));
        assert_eq!(files.list(folder.path(), "json"), [bad]);
    }
}

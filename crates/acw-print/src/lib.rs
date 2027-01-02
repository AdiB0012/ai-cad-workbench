//! Manufacturing targets and printer profiles (docs/architecture.md,
//! "Checks and targets").
//!
//! It holds the printer profiles (D-07) and the manufacturing targets made
//! from them (F-800). The built-in Bambu Lab P1P and P1S profiles (F-801)
//! ship as TOML files in `data/printers/`, compiled into the app: build
//! volume, usable area with its edge margin and exclusion zones,
//! enclosure, nozzles with their layer heights, and plates. Every group of
//! values cites where Bambu Lab published it. Other printers are imported
//! from the presets of an installed OrcaSlicer or PrusaSlicer (F-500).
//!
//! - [`connect`]: Bambu Connect on this computer, and how it gets a sliced
//!   plate (F-807).
//! - [`outline`]: a part from above, and the room it takes when it is turned.
//! - [`packing`]: several parts on one plate, and as few plates as they need
//!   (F-511).
//! - [`profile`]: the profile, how it is read and the rules it keeps.
//! - [`builtin`]: the profiles that ship with the app.
//! - [`library`]: the built-in and the imported printers as one list.
//! - [`slicer`]: the printer presets of an installed slicer.
//! - [`open`]: the slicer programs on this computer, and how one is started
//!   with a part's file (F-509).
//! - [`target`]: manufacturing targets (F-800, D-12): the printer, nozzle,
//!   plate, material and fit table a part is made for, pinned with their
//!   values in `targets.lock` (AD-13).
//! - [`volume`]: whether a part fits a printer's usable volume, as it lies or
//!   turned about Z, and by how much it reaches past it along each axis
//!   (F-802).
//!
//! The default fit table each built-in profile ships per material (F-501,
//! D-07) lives in `acw-rules`, keyed by the profile's id and the
//! material, since fit math is the rules engine's (AD-04). An imported
//! printer builds with the default tables of the built-in one it names,
//! until the user calibrates it ([`PrinterProfile::fit_key`]). A project
//! pins the table it builds with in `targets.lock`, values included
//! (AD-13).

pub mod connect;
pub mod error;
pub mod library;
pub mod open;
pub mod outline;
pub mod packing;
pub mod profile;
pub mod slice;
pub mod slicer;
pub mod target;
pub mod volume;

pub use error::Error;
pub use library::{Entry, Origin, printers};
pub use outline::{Outline, Turned};
pub use profile::{
    BuildVolume, Enclosure, ExclusionZone, Imported, Nozzle, NozzleMaterial, Plate, PrinterProfile,
    Slicer, Source, Usable,
};
pub use target::{Catalog, Connection, NozzleChoice, Selection, SelectionChange, Target};
pub use volume::{VolumeFit, VolumeVerdict};

/// The built-in profiles, by id, with the text of their files.
const BUILTIN: [(&str, &str); 2] = [
    (
        "bambu-lab-p1p",
        include_str!("../data/printers/bambu-lab-p1p.toml"),
    ),
    (
        "bambu-lab-p1s",
        include_str!("../data/printers/bambu-lab-p1s.toml"),
    ),
];

/// The ids of the built-in profiles, in the order [`builtin`] returns them.
pub fn builtin_ids() -> impl Iterator<Item = &'static str> {
    BUILTIN.iter().map(|(id, _)| *id)
}

/// Every built-in printer profile, read and checked (F-801). The files are
/// part of the app, and the tests read each one, so an error here means a
/// broken build.
pub fn builtin() -> Result<Vec<PrinterProfile>, Error> {
    BUILTIN
        .iter()
        .map(|(id, text)| read_builtin(id, text))
        .collect()
}

/// The built-in profile with this id, or None if no built-in profile has
/// it.
pub fn builtin_profile(id: &str) -> Result<Option<PrinterProfile>, Error> {
    BUILTIN
        .iter()
        .find(|(file_id, _)| *file_id == id)
        .map(|(file_id, text)| read_builtin(file_id, text))
        .transpose()
}

fn read_builtin(id: &str, text: &str) -> Result<PrinterProfile, Error> {
    let label = format!("{id}.toml");
    let profile = PrinterProfile::parse(&label, text)?;
    if profile.id != id {
        return Err(Error::Invalid {
            profile: label,
            message: format!("the file holds the profile {:?}", profile.id),
        });
    }
    Ok(profile)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_must_hold_the_profile_it_is_named_for() {
        let text = include_str!("../data/printers/bambu-lab-p1p.toml");
        let err = read_builtin("bambu-lab-p1s", text).unwrap_err();
        assert_eq!(
            err.to_string(),
            "printer profile bambu-lab-p1s.toml: the file holds the profile \"bambu-lab-p1p\""
        );
    }

    #[test]
    fn finds_a_builtin_profile_by_id() {
        let p1s = builtin_profile("bambu-lab-p1s").unwrap().unwrap();
        assert_eq!(p1s.name, "Bambu Lab P1S");
        assert_eq!(builtin_profile("bambu-lab-x1c").unwrap(), None);
    }

    #[test]
    fn every_builtin_printer_has_print_defaults_for_each_nozzle() {
        for printer in builtin().unwrap() {
            for nozzle in &printer.nozzles {
                assert!(
                    printer.print_defaults(nozzle.diameter_mm).is_some(),
                    "{} lacks print defaults for its {} mm nozzle",
                    printer.id,
                    nozzle.diameter_mm
                );
            }
        }
    }

    #[test]
    fn ids_match_the_profiles_in_order() {
        let ids: Vec<String> = builtin().unwrap().into_iter().map(|p| p.id).collect();
        assert_eq!(ids, builtin_ids().collect::<Vec<_>>());
    }
}

//! The printers the user sees (F-500, F-801): the built-in ones, then the
//! ones imported from a slicer.
//!
//! The library database keeps an imported printer as a row of its id and
//! the profile's TOML. A row that cannot be read stays in the list with
//! its error, so the user can see it and remove it; it never takes down
//! the others.

use serde::Serialize;

use crate::builtin;
use crate::error::Error;
use crate::profile::PrinterProfile;

/// Where a printer in the list comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    /// Ships with the app.
    BuiltIn,
    /// Imported from a slicer.
    Imported,
}

/// One printer of the list.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub id: String,
    pub origin: Origin,
    /// The profile, or why the library's row for it cannot be read.
    pub printer: Result<PrinterProfile, Error>,
}

/// The list: the built-in printers in their own order, then the imported
/// ones by name. `rows` pairs each row's id with its TOML. An error means
/// a built-in profile is broken, which the tests rule out.
pub fn printers<'a>(
    rows: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Result<Vec<Entry>, Error> {
    let mut entries: Vec<Entry> = builtin()?
        .into_iter()
        .map(|printer| Entry {
            id: printer.id.clone(),
            origin: Origin::BuiltIn,
            printer: Ok(printer),
        })
        .collect();
    let mut imported: Vec<Entry> = rows
        .into_iter()
        .map(|(id, text)| Entry {
            id: id.to_string(),
            origin: Origin::Imported,
            printer: read_row(id, text),
        })
        .collect();
    imported.sort_by_cached_key(|e| {
        let name = e.printer.as_ref().map_or("", |p| p.name.as_str());
        (name.to_lowercase(), e.id.clone())
    });
    entries.extend(imported);
    Ok(entries)
}

/// A library row's printer: an imported one, whose id must be the row's.
pub fn read_row(id: &str, text: &str) -> Result<PrinterProfile, Error> {
    let label = format!("{id} (library)");
    let printer = PrinterProfile::parse(&label, text)?;
    let refused = |message: String| Error::Invalid {
        profile: label.clone(),
        message,
    };
    if printer.id != id {
        return Err(refused(format!(
            "the row holds the printer {:?}",
            printer.id
        )));
    }
    if printer.imported.is_none() {
        return Err(refused("the library keeps only imported printers".into()));
    }
    Ok(printer)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::{Imported, Slicer};
    use crate::{builtin_ids, builtin_profile};

    fn imported(id: &str, name: &str) -> PrinterProfile {
        let mut p = builtin_profile("bambu-lab-p1s").unwrap().unwrap();
        p.id = id.into();
        p.name = name.into();
        p.fit_printer = Some("bambu-lab-p1s".into());
        p.imported = Some(Imported {
            slicer: Slicer::OrcaSlicer,
            preset: name.into(),
        });
        p.build_volume.cite.clear();
        p.usable.cite.clear();
        p.usable.exclusion_zones.clear();
        p.enclosure = None;
        for n in &mut p.nozzles {
            n.cite.clear();
        }
        for plate in &mut p.plates {
            plate.cite.clear();
        }
        p.print_defaults.clear();
        p.sources.clear();
        p
    }

    #[test]
    fn imported_printers_follow_the_built_in_ones_by_name() {
        let zeta = imported("user-a", "zeta").to_toml().unwrap();
        let alpha = imported("user-b", "Alpha").to_toml().unwrap();
        let list = printers([("user-a", zeta.as_str()), ("user-b", alpha.as_str())]).unwrap();
        let ids: Vec<&str> = list.iter().map(|e| e.id.as_str()).collect();
        let mut expected: Vec<&str> = builtin_ids().collect();
        expected.extend(["user-b", "user-a"]);
        assert_eq!(ids, expected);
        assert_eq!(list[0].origin, Origin::BuiltIn);
        assert_eq!(list[2].origin, Origin::Imported);
        assert!(list.iter().all(|e| e.printer.is_ok()));
    }

    #[test]
    fn a_row_that_cannot_be_read_stays_with_its_error() {
        let other = imported("user-other", "Other").to_toml().unwrap();
        let shipped = builtin_profile("bambu-lab-p1s").unwrap().unwrap();
        let shipped = shipped.to_toml().unwrap();
        let rows = [
            ("user-a", "id = "),
            ("user-b", other.as_str()),
            ("bambu-lab-p1s", shipped.as_str()),
        ];
        let list = printers(rows).unwrap();
        let errors: Vec<String> = list
            .iter()
            .filter_map(|e| e.printer.as_ref().err().map(ToString::to_string))
            .collect();
        assert_eq!(errors.len(), 3, "{errors:?}");
        assert!(errors.iter().any(|e| e.contains("does not parse")));
        assert!(
            errors
                .iter()
                .any(|e| e.contains("holds the printer \"user-other\""))
        );
        assert!(errors.iter().any(|e| e.contains("only imported printers")));
    }
}

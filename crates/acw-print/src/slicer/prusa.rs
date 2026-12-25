//! PrusaSlicer's printer presets (F-500), as its versions 2.6 to 2.9 keep
//! them:
//!
//! - `PrusaSlicer.ini`: the app's settings. A section `[vendor:<Vendor>]`
//!   lists the printers the user added, as `model:<model> = 0.4;0.6` with
//!   the nozzle sizes.
//! - `vendor/<Vendor>.ini`: a vendor's presets, one section each. A printer
//!   preset is `[printer:<name>]`, and `inherits` lists the presets it
//!   builds on. A name between asterisks exists only to be built on.
//! - `printer/*.ini`: the presets the user saved, each with every setting.

use std::collections::BTreeMap;

use super::convert::{self, Raw, Settings};
use super::presets::{Bundle, Preset, split_list};
use super::{Files, Found, Models, Refusal, added_presets, stem};
use crate::profile::Slicer;

/// Every printer preset the user has in PrusaSlicer.
pub(super) fn presets(files: &mut Files<'_>) -> Vec<Found> {
    let models = added_models(files);
    let vendors = vendors(files);

    let mut found: Vec<Found> = Vec::new();
    for path in files.list(&files.root.join("printer"), "ini") {
        let Some(text) = files.text(&path) else {
            continue;
        };
        let name = stem(&path);
        let fields: BTreeMap<&str, &str> = ini(&text)
            .into_iter()
            .filter(|line| line.section.is_empty())
            .map(|line| (line.key, line.value))
            .collect();
        // The preset it was saved from tells whose printer it is.
        let vendor = split_list(fields.get("inherits").copied().unwrap_or_default())
            .iter()
            .find_map(|parent| vendors.iter().find(|b| b.find(parent).is_some()))
            .map_or("", |bundle| bundle.vendor.as_str());
        let printer = match settings(&fields) {
            (settings, None) => convert::printer(Slicer::PrusaSlicer, &name, vendor, &settings),
            (_, Some(detail)) => Err(Refusal::Unreadable { detail }),
        };
        found.push(Found {
            preset: name,
            own: true,
            vendor: vendor.to_string(),
            printer,
        });
    }
    found.sort_by_cached_key(|f| f.preset.to_lowercase());

    found.extend(added_presets(files, Slicer::PrusaSlicer, &vendors, &models));
    found
}

/// The printers the user added.
fn added_models(files: &mut Files<'_>) -> Models {
    let path = files.root.join(Slicer::PrusaSlicer.settings_file());
    let Some(text) = files.text(&path) else {
        return Models::new();
    };
    ini(&text)
        .iter()
        .filter_map(|line| {
            let vendor = line.section.strip_prefix("vendor:")?;
            let model = line.key.strip_prefix("model:")?;
            Some((vendor, model, line.value))
        })
        .flat_map(|(vendor, model, variants)| {
            split_list(variants)
                .into_iter()
                .map(move |variant| (vendor.to_string(), model.to_string(), variant))
        })
        .collect()
}

/// The vendors' printer presets, by the vendor's name.
fn vendors(files: &mut Files<'_>) -> Vec<Bundle> {
    let mut bundles = Vec::new();
    for path in files.list(&files.root.join("vendor"), "ini") {
        let Some(text) = files.text(&path) else {
            continue;
        };
        let id = stem(&path);
        let mut vendor = id.clone();
        let mut sections: BTreeMap<&str, BTreeMap<&str, &str>> = BTreeMap::new();
        for line in ini(&text) {
            if line.section == "vendor" && line.key == "name" {
                vendor = line.value.to_string();
            }
            if let Some(name) = line.section.strip_prefix("printer:") {
                let fields = sections.entry(name.trim()).or_default();
                fields.insert(line.key, line.value);
            }
        }
        let presets = sections
            .into_iter()
            .map(|(name, fields)| {
                let list = |key| split_list(fields.get(key).copied().unwrap_or_default());
                let (settings, wrong) = settings(&fields);
                Preset {
                    name: name.to_string(),
                    renamed_from: list("renamed_from"),
                    parents: list("inherits"),
                    selectable: !name.starts_with('*'),
                    settings,
                    wrong,
                }
            })
            .collect();
        bundles.push(Bundle::new(id, vendor, presets).listed_in(path));
    }
    bundles.sort_by_cached_key(|b| (b.vendor.to_lowercase(), b.id.clone()));
    bundles
}

/// The settings that read, and why one does not.
fn settings(fields: &BTreeMap<&str, &str>) -> (Settings, Option<String>) {
    let mut settings = Settings::default();
    let mut wrong = None;
    for (key, value) in fields {
        if let Err(detail) = settings.set(key, Raw::Text(vec![value.to_string()])) {
            wrong = Some(detail);
        }
    }
    (settings, wrong)
}

/// One `key = value` line of an INI file and the section it is in.
pub(crate) struct Line<'a> {
    pub section: &'a str,
    pub key: &'a str,
    pub value: &'a str,
}

/// The lines of an INI file. Comments, which start with `#` or `;`, and
/// lines without a key are left out, as in PrusaSlicer.
pub(crate) fn ini(text: &str) -> Vec<Line<'_>> {
    let mut section = "";
    let mut lines = Vec::new();
    for line in text.lines().map(str::trim) {
        if line.starts_with(['#', ';']) {
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = name.trim();
        } else if let Some((key, value)) = line.split_once('=') {
            lines.push(Line {
                section,
                key: key.trim(),
                value: value.trim(),
            });
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::super::{Refusal, Scan, scan_folder};
    use super::*;

    const VENDOR: &str = r"# Print profiles for the Acme printers.
[vendor]
name = Acme Inc
config_version = 1.2.0

[printer_model:ONE]
name = Acme One
variants = 0.4; 0.6

[print:*common*]
layer_height = 0.2

[printer:*common*]
printer_technology = FFF
; a comment
bed_shape = 0x0,250x0,250x210,0x210
max_print_height = 100
nozzle_diameter = 0.4
min_layer_height = 0.07
max_layer_height = 0.25
start_gcode = G28 ; home = all\nG1 Z5

[printer:*tall*]
max_print_height = 210

[printer:Acme One 0.4]
inherits = *common*; *tall*
printer_model = ONE
printer_variant = 0.4

[printer:Acme One 0.6]
inherits = Acme One 0.4
renamed_from = Acme Uno 0.6
printer_variant = 0.6
nozzle_diameter = 0.6
max_layer_height = 0.4

[printer:Acme Glow]
inherits = *common*
printer_technology = SLA
printer_model = GLOW
printer_variant = default

[printer:Acme Lost]
inherits = *gone*
printer_model = LOST
printer_variant = 0.4
";

    fn folder(files: &[(&str, &str)]) -> tempfile::TempDir {
        let folder = tempfile::tempdir().unwrap();
        for (path, text) in files {
            let path = folder.path().join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        folder
    }

    fn scan(files: &[(&str, &str)]) -> Scan {
        scan_folder(Slicer::PrusaSlicer, folder(files).path())
    }

    fn names(scan: &Scan) -> Vec<(&str, bool, &str)> {
        scan.presets
            .iter()
            .map(|p| (p.preset.as_str(), p.own, p.vendor.as_str()))
            .collect()
    }

    #[test]
    fn lists_the_printers_the_user_added_and_no_others() {
        let app = "version = 2.9.8\r\n\r\n[presets]\r\nprinter = Acme One 0.6\r\n\r\n\
                   [vendor:Acme]\r\nmodel:ONE = 0.6;0.4\r\n\r\n[vendor:Other]\r\nmodel:LOST = 0.4\r\n";
        let scan = scan(&[("PrusaSlicer.ini", app), ("vendor/Acme.ini", VENDOR)]);
        assert_eq!(scan.problems, []);
        assert_eq!(
            names(&scan),
            [
                ("Acme One 0.4", false, "Acme Inc"),
                ("Acme One 0.6", false, "Acme Inc"),
            ]
        );
        let p = scan
            .preset("Acme One 0.6")
            .unwrap()
            .printer
            .clone()
            .unwrap();
        let b = &p.build_volume;
        // The later parent of the preset it builds on wins.
        assert_eq!((b.x_mm, b.y_mm, b.z_mm), (250.0, 210.0, 210.0));
        let n = &p.nozzles[0];
        assert_eq!(
            (n.diameter_mm, n.min_layer_mm, n.max_layer_mm),
            (0.6, 0.07, 0.4)
        );
        assert_eq!(p.vendor, "Acme Inc");
        assert_eq!(p.id, "user-prusaslicer");
    }

    #[test]
    fn says_why_a_preset_cannot_be_imported() {
        let app = "[vendor:Acme]\nmodel:GLOW = default\nmodel:LOST = 0.4\n";
        let scan = scan(&[("PrusaSlicer.ini", app), ("vendor/Acme.ini", VENDOR)]);
        let refusal = |name| scan.preset(name).unwrap().printer.clone().unwrap_err();
        assert_eq!(refusal("Acme Glow"), Refusal::Resin);
        assert_eq!(
            refusal("Acme Lost"),
            Refusal::MissingParent {
                parent: "*gone*".into()
            }
        );
    }

    #[test]
    fn a_name_is_listed_once_as_the_users_own_preset() {
        let app = "[vendor:Acme]\nmodel:ONE = 0.4\n";
        let own = "bed_shape = 0x0,250x0,250x210,0x210\nmax_print_height = 190\n\
                   nozzle_diameter = 0.4\n";
        let scan = scan(&[
            ("PrusaSlicer.ini", app),
            ("vendor/Acme.ini", VENDOR),
            ("printer/Acme One 0.4.ini", own),
        ]);
        assert_eq!(names(&scan), [("Acme One 0.4", true, "")]);
    }

    #[test]
    fn a_users_preset_holds_every_setting_itself() {
        let own = "# generated by PrusaSlicer 2.9.8\nbed_shape = 0x0,250x0,250x210,0x210\n\
                   max_print_height = 190\nnozzle_diameter = 0.4,0.4\nmin_layer_height = 0.07,0.07\n\
                   max_layer_height = 0,0\nprinter_technology = FFF\nprinter_model = ONE\n\
                   inherits = \"Acme Uno 0.6\"\n";
        let bare = own.replace("\"Acme Uno 0.6\"", "");
        let odd = own.replace("190", "high");
        let scan = scan(&[
            ("PrusaSlicer.ini", ""),
            ("vendor/Acme.ini", VENDOR),
            ("printer/workshop.ini", own),
            ("printer/Bare.ini", &bare),
            ("printer/Odd.ini", &odd),
            ("printer/notes.txt", "not a preset"),
        ]);
        assert_eq!(scan.problems, []);
        assert_eq!(
            names(&scan),
            [
                ("Bare", true, ""),
                ("Odd", true, "Acme Inc"),
                ("workshop", true, "Acme Inc"),
            ]
        );
        let p = scan.preset("workshop").unwrap().printer.clone().unwrap();
        assert_eq!(p.build_volume.z_mm, 190.0);
        assert_eq!(p.nozzles.len(), 1);
        assert_eq!(p.nozzles[0].max_layer_mm, 0.3);
        assert_eq!(
            scan.preset("Bare")
                .unwrap()
                .printer
                .as_ref()
                .unwrap()
                .vendor,
            "Custom"
        );
        let refusal = scan.preset("Odd").unwrap().printer.clone().unwrap_err();
        assert!(
            refusal.to_string().contains("max_print_height"),
            "{refusal}"
        );
    }

    #[test]
    fn a_file_that_does_not_read_is_named() {
        let folder = folder(&[("PrusaSlicer.ini", ""), ("vendor/Acme.ini", VENDOR)]);
        std::fs::write(folder.path().join("vendor/Bad.ini"), [0xff]).unwrap();
        let scan = scan_folder(Slicer::PrusaSlicer, folder.path());
        assert_eq!(scan.presets, []);
        assert_eq!(scan.problems.len(), 1);
        assert!(scan.problems[0].file.ends_with("Bad.ini"));
    }
}

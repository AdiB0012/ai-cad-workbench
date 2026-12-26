//! OrcaSlicer's printer presets (F-500), as its versions 2.2 to 2.5 keep
//! them:
//!
//! - `OrcaSlicer.conf`: the app's settings as JSON, with a line for its
//!   checksum at the end. `models` lists the printers the user added, by
//!   vendor, model and nozzle size, and `app.preset_folder` names the
//!   user's folder: `default`, or that of the account signed in.
//! - `user/<folder>/machine/*.json`: the presets the user saved. One holds
//!   only what differs from the preset it builds on. The presets in `base`
//!   there build on none.
//! - `system/<Vendor>.json` with `system/<Vendor>/`: the vendor's presets,
//!   a file each, until version 2.4.
//! - `system/<Vendor>.opc`: the same as one binary file, from version 2.5
//!   ([`super::cache`]).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

use serde_json::Value;

use super::convert::{self, Raw, Settings};
use super::presets::{Bundle, Preset, Resolver, split_list};
use super::{Files, Found, Models, added_presets, cache, read_bytes, read_text, stem};
use crate::profile::Slicer;

/// Every printer preset the user has in OrcaSlicer.
pub(super) fn presets(files: &mut Files<'_>) -> Vec<Found> {
    let (models, user_folder) = app_settings(files);
    let vendors = vendors(files);
    let own = own_presets(files, &user_folder);

    let mut resolver = Resolver::new(&vendors, Some(&own));
    let mut found: Vec<Found> = own
        .presets()
        .iter()
        .map(|preset| {
            let vendor = vendor_behind(preset, &own, &resolver);
            let printer = resolver.settings(preset, &own).and_then(|settings| {
                convert::printer(Slicer::OrcaSlicer, &preset.name, vendor, &settings)
            });
            Found {
                preset: preset.name.clone(),
                own: true,
                vendor: vendor.to_string(),
                printer,
            }
        })
        .collect();

    found.extend(added_presets(files, Slicer::OrcaSlicer, &vendors, &models));
    found
}

/// The vendor whose preset the user's one builds on in the end, or nothing
/// if it builds on none.
fn vendor_behind<'a>(preset: &Preset, own: &'a Bundle, resolver: &Resolver<'a>) -> &'a str {
    let mut seen = BTreeSet::new();
    let mut parent = preset.parents.first();
    while let Some(name) = parent.filter(|name| seen.insert(*name)) {
        match resolver.parent(own, name) {
            Some((_, home)) if !std::ptr::eq(home, own) => return &home.vendor,
            Some((next, _)) => parent = next.parents.first(),
            None => break,
        }
    }
    ""
}

/// The printers the user added, and the name of the user's folder.
fn app_settings(files: &mut Files<'_>) -> (Models, String) {
    let path = files.root.join(Slicer::OrcaSlicer.settings_file());
    let mut models = Models::new();
    let mut folder = String::new();
    if let Some(text) = files.text(&path) {
        match conf(&text) {
            Ok(conf) => {
                folder = string(&conf["app"]["preset_folder"]).to_string();
                for model in conf["models"].as_array().into_iter().flatten() {
                    for variant in split_list(string(&model["nozzle_diameter"])) {
                        models.insert((
                            string(&model["vendor"]).to_string(),
                            string(&model["model"]).to_string(),
                            variant,
                        ));
                    }
                }
            }
            Err(detail) => files.problem(&path, detail),
        }
    }
    (models, user_folder(&folder))
}

/// The JSON of OrcaSlicer's settings file, which Bambu Studio's has the
/// form of. The checksum after it is not JSON.
pub(crate) fn conf(text: &str) -> Result<Value, String> {
    serde_json::Deserializer::from_str(text)
        .into_iter::<Value>()
        .next()
        .ok_or("the file is empty")?
        .map_err(|err| err.to_string())
}

/// The folder of `user` the settings file names. The name is one folder,
/// never a way out of it.
pub(crate) fn user_folder(named: &str) -> String {
    if named.is_empty() || !is_inside(Path::new(named)) {
        "default".into()
    } else {
        named.into()
    }
}

/// The presets the user saved. OrcaSlicer names them by their file.
fn own_presets(files: &mut Files<'_>, user_folder: &str) -> Bundle {
    let machine = files.root.join("user").join(user_folder).join("machine");
    let mut paths = files.list(&machine, "json");
    paths.extend(files.list(&machine.join("base"), "json"));
    let mut presets = Vec::new();
    for path in paths {
        let Some(text) = files.text(&path) else {
            continue;
        };
        match read_preset(&text) {
            Ok(preset) => presets.push(Preset {
                name: stem(&path),
                selectable: true,
                ..preset
            }),
            Err(detail) => files.problem(&path, detail),
        }
    }
    presets.sort_by_cached_key(|p: &Preset| p.name.to_lowercase());
    Bundle::new("user".into(), String::new(), presets)
}

/// The vendors' presets. Where OrcaSlicer has both a vendor's JSON files
/// and its binary file, it uses the binary one unless that is older, and
/// so does this.
fn vendors(files: &mut Files<'_>) -> Vec<Bundle> {
    let system = files.root.join("system");
    let mut sources: BTreeMap<String, (Option<PathBuf>, Option<PathBuf>)> = BTreeMap::new();
    for path in files.list(&system, "json") {
        let id = stem(&path);
        sources.entry(id).or_default().0 = Some(path);
    }
    for path in files.list(&system, "opc") {
        let id = stem(&path);
        sources.entry(id).or_default().1 = Some(path);
    }

    let mut bundles = Vec::new();
    for (id, (json, opc)) in sources {
        let list = json.clone();
        let index = json.and_then(|path| {
            let read = read_text(&path).and_then(|text| {
                serde_json::from_str::<Value>(&text).map_err(|err| err.to_string())
            });
            match read {
                Ok(index) => Some(index),
                Err(detail) => {
                    files.problem(&path, detail);
                    None
                }
            }
        });
        let binary = opc.and_then(|path| {
            match read_bytes(&path).and_then(|bytes| cache::read(&id, &bytes)) {
                Ok(mut cache) => {
                    cache.bundle.file = path;
                    Some(cache)
                }
                Err(detail) => {
                    files.problem(&path, detail);
                    None
                }
            }
        });
        bundles.push(match (index, binary) {
            (None, None) => continue,
            (None, Some(binary)) => binary.bundle,
            (Some(index), Some(binary))
                if version(string(&index["version"])) <= version(&binary.version) =>
            {
                binary.bundle
            }
            (Some(index), _) => {
                vendor_files(files, &system, id, &index).listed_in(list.unwrap_or_default())
            }
        });
    }
    bundles.sort_by_cached_key(|b| (b.vendor.to_lowercase(), b.id.clone()));
    bundles
}

/// A version such as `02.00.00.54` as numbers, which compare in order.
pub(crate) fn version(text: &str) -> Vec<u32> {
    let numbers = text.split(['.', '-', '+']);
    numbers.map_while(|n| n.parse().ok()).collect()
}

/// A vendor's presets from its JSON files, which its index lists.
fn vendor_files(files: &mut Files<'_>, system: &Path, id: String, index: &Value) -> Bundle {
    let folder = system.join(&id);
    let vendor = match string(&index["name"]) {
        "" => id.clone(),
        name => name.to_string(),
    };
    let mut presets = Vec::new();
    for listed in index["machine_list"].as_array().into_iter().flatten() {
        let sub_path = Path::new(string(&listed["sub_path"]));
        if !is_inside(sub_path) {
            files.problem(sub_path, "the path leads out of the vendor's folder");
            continue;
        }
        let path = folder.join(sub_path);
        let Some(text) = files.text(&path) else {
            continue;
        };
        match read_preset(&text) {
            Ok(mut preset) => {
                if preset.name.is_empty() {
                    preset.name = string(&listed["name"]).to_string();
                }
                presets.push(preset);
            }
            Err(detail) => files.problem(&path, detail),
        }
    }
    Bundle::new(id, vendor, presets)
}

/// Whether a path from the slicer's files stays in the folder it is joined
/// to.
pub(crate) fn is_inside(path: &Path) -> bool {
    path.components().next().is_some()
        && path.components().all(|c| matches!(c, Component::Normal(_)))
}

/// A preset's JSON file. A value that makes no sense refuses the preset
/// alone, not the file, since a preset that builds on it says so too.
fn read_preset(text: &str) -> Result<Preset, String> {
    let json: Value = serde_json::from_str(text).map_err(|err| err.to_string())?;
    let fields = json.as_object().ok_or("the file is not a JSON object")?;
    let mut settings = Settings::default();
    let mut wrong = None;
    for (key, value) in fields {
        if let Err(detail) = settings.set(key, Raw::Text(texts(value))) {
            wrong = Some(detail);
        }
    }
    let inherits = string(&json["inherits"]).to_string();
    Ok(Preset {
        name: string(&json["name"]).to_string(),
        renamed_from: split_list(string(&json["renamed_from"])),
        parents: std::iter::once(inherits)
            .chain(texts(&json["include"]))
            .filter(|parent| !parent.is_empty())
            .collect(),
        selectable: string(&json["instantiation"]) == "true",
        settings,
        wrong,
    })
}

pub(crate) fn string(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

/// A value's texts: a text alone, or a list's. OrcaSlicer writes numbers as
/// text; one written as a number reads the same.
pub(crate) fn texts(value: &Value) -> Vec<String> {
    match value {
        Value::String(text) => vec![text.clone()],
        Value::Number(number) => vec![number.to_string()],
        Value::Array(items) => items.iter().flat_map(texts).collect(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::super::cache::test_file::{Printer, Value as Stored, body, file};
    use super::super::{Problem, Refusal, Scan, scan_folder};
    use super::*;
    use crate::profile::NozzleMaterial;

    struct Folder(tempfile::TempDir);

    impl Folder {
        fn new() -> Self {
            Self(tempfile::tempdir().unwrap())
        }

        fn write(&self, path: &str, bytes: impl AsRef<[u8]>) -> &Self {
            let path = self.0.path().join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, bytes).unwrap();
            self
        }

        fn scan(&self) -> Scan {
            scan_folder(Slicer::OrcaSlicer, self.0.path())
        }
    }

    /// The app's settings, with the user's printers and the checksum line
    /// OrcaSlicer puts last.
    fn conf(folder: &str, models: &[(&str, &str, &str)]) -> String {
        let models: Vec<Value> = models
            .iter()
            .map(|(vendor, model, sizes)| {
                serde_json::json!({ "vendor": vendor, "model": model, "nozzle_diameter": sizes })
            })
            .collect();
        let conf = serde_json::json!({ "app": { "preset_folder": folder }, "models": models });
        format!("{conf:#}\n# MD5 checksum 0123456789ABCDEF\n")
    }

    /// A vendor's JSON files: a common preset, one per nozzle size, and
    /// one for another printer.
    fn acme(folder: &Folder, version: &str, height: &str) {
        folder
            .write(
                "system/Acme.json",
                serde_json::json!({
                    "name": "Acme Inc",
                    "version": version,
                    "machine_model_list": [],
                    "machine_list": [
                        { "name": "acme_common", "sub_path": "machine/acme_common.json" },
                        { "name": "Acme One 0.4 nozzle", "sub_path": "machine/one-4.json" },
                        { "name": "Acme One 0.6 nozzle", "sub_path": "machine/one-6.json" },
                        { "name": "Acme Two 0.4 nozzle", "sub_path": "machine/two.json" },
                    ],
                })
                .to_string(),
            )
            .write(
                "system/Acme/machine/acme_common.json",
                serde_json::json!({
                    "type": "machine",
                    "name": "acme_common",
                    "from": "system",
                    "instantiation": "false",
                    "printer_technology": "FFF",
                    "printable_area": ["0x0", "220x0", "220x200", "0x200"],
                    "printable_height": height,
                    "bed_exclude_area": ["0x0"],
                    "nozzle_diameter": ["0.4"],
                    "nozzle_type": ["brass"],
                    "min_layer_height": ["0.08"],
                    "max_layer_height": ["0.28"],
                })
                .to_string(),
            )
            .write(
                "system/Acme/machine/one-4.json",
                serde_json::json!({
                    "name": "Acme One 0.4 nozzle",
                    "inherits": "acme_common",
                    "instantiation": "true",
                    "renamed_from": "Acme 1 0.4 nozzle",
                    "printer_model": "Acme One",
                    "printer_variant": "0.4",
                })
                .to_string(),
            )
            .write(
                "system/Acme/machine/one-6.json",
                serde_json::json!({
                    "name": "Acme One 0.6 nozzle",
                    "inherits": "Acme One 0.4 nozzle",
                    "instantiation": "true",
                    "printer_variant": "0.6",
                    "nozzle_diameter": ["0.6"],
                    "max_layer_height": ["0.42"],
                })
                .to_string(),
            )
            .write(
                "system/Acme/machine/two.json",
                serde_json::json!({
                    "name": "Acme Two 0.4 nozzle",
                    "inherits": "acme_common",
                    "instantiation": "true",
                    "printer_model": "Acme Two",
                    "printer_variant": "0.4",
                })
                .to_string(),
            );
    }

    /// The same vendor as the binary file of version 2.5, taller by its
    /// version.
    fn acme_cache(version: &'static str, height: f64) -> Vec<u8> {
        let common = Printer {
            name: "acme_common",
            values: vec![
                (
                    "printable_area",
                    Stored::Points(vec![[0.0, 0.0], [220.0, 0.0], [220.0, 200.0], [0.0, 200.0]]),
                ),
                ("printable_height", Stored::Number(height)),
                ("nozzle_diameter", Stored::Numbers(vec![0.4])),
            ],
            ..Printer::default()
        };
        let one = Printer {
            name: "Acme One 0.4 nozzle",
            inherits: "acme_common",
            selectable: true,
            values: vec![
                ("printer_model", Stored::Text("Acme One")),
                ("printer_variant", Stored::Text("0.4")),
            ],
            ..Printer::default()
        };
        file(&body("Acme Inc", version, &[common, one]))
    }

    fn names(scan: &Scan) -> Vec<(&str, bool, &str)> {
        scan.presets
            .iter()
            .map(|p| (p.preset.as_str(), p.own, p.vendor.as_str()))
            .collect()
    }

    fn height(scan: &Scan, preset: &str) -> f64 {
        let printer = scan.preset(preset).unwrap().printer.as_ref().unwrap();
        printer.build_volume.z_mm
    }

    #[test]
    fn lists_the_printers_the_user_added_and_no_others() {
        let folder = Folder::new();
        folder.write(
            "OrcaSlicer.conf",
            conf("", &[("Acme", "Acme One", r#""0.4";"0.6""#)]),
        );
        acme(&folder, "02.01.00.00", "250");
        let scan = folder.scan();
        assert_eq!(scan.problems, []);
        assert_eq!(
            names(&scan),
            [
                ("Acme One 0.4 nozzle", false, "Acme Inc"),
                ("Acme One 0.6 nozzle", false, "Acme Inc"),
            ]
        );
        let six = scan.preset("Acme One 0.6 nozzle").unwrap();
        let six = six.printer.as_ref().unwrap();
        assert_eq!(six.build_volume.x_mm, 220.0);
        assert_eq!(six.nozzles[0].diameter_mm, 0.6);
        assert_eq!(six.nozzles[0].material, NozzleMaterial::Brass);
        assert_eq!(
            (six.nozzles[0].min_layer_mm, six.nozzles[0].max_layer_mm),
            (0.08, 0.42)
        );

        // One nozzle size alone.
        folder.write(
            "OrcaSlicer.conf",
            conf(
                "",
                &[("Acme", "Acme One", "0.6"), ("Other", "Acme Two", "0.4")],
            ),
        );
        assert_eq!(
            names(&folder.scan()),
            [("Acme One 0.6 nozzle", false, "Acme Inc")]
        );
    }

    #[test]
    fn a_users_preset_takes_the_rest_from_the_vendors() {
        let folder = Folder::new();
        acme(&folder, "02.01.00.00", "250");
        folder
            .write("OrcaSlicer.conf", conf("1234", &[]))
            .write(
                "user/1234/machine/Workshop.json",
                // The name in the file does not count, as in OrcaSlicer.
                r#"{ "name": "Old", "inherits": "Acme 1 0.4 nozzle", "from": "User",
                     "printable_height": "180", "nozzle_type": ["hardened_steel"] }"#,
            )
            .write(
                "user/1234/machine/base/Homemade.json",
                r#"{ "name": "Homemade", "from": "User", "printable_height": "300",
                     "printable_area": ["0x0", "300x0", "300x300", "0x300"],
                     "nozzle_diameter": ["0.4"], "printer_model": "Homemade" }"#,
            )
            .write(
                "user/1234/machine/Homemade tall.json",
                r#"{ "inherits": "Homemade", "printable_height": "600" }"#,
            )
            .write(
                "user/1234/machine/Lost.json",
                r#"{ "inherits": "Gone 0.4 nozzle" }"#,
            )
            .write("user/1234/machine/Workshop.info", "sync_info = ")
            .write("user/default/machine/Not mine.json", "{}");
        let scan = folder.scan();
        assert_eq!(scan.problems, []);
        assert_eq!(
            names(&scan),
            [
                ("Homemade", true, ""),
                ("Homemade tall", true, ""),
                ("Lost", true, ""),
                ("Workshop", true, "Acme Inc"),
            ]
        );
        let workshop = scan.preset("Workshop").unwrap().printer.clone().unwrap();
        assert_eq!(workshop.name, "Workshop");
        assert_eq!(workshop.vendor, "Acme Inc");
        assert_eq!(workshop.build_volume.z_mm, 180.0);
        assert_eq!(workshop.build_volume.y_mm, 200.0);
        assert_eq!(workshop.nozzles[0].material, NozzleMaterial::HardenedSteel);
        let tall = scan.preset("Homemade tall").unwrap();
        let tall = tall.printer.clone().unwrap();
        assert_eq!(tall.vendor, "Custom");
        assert_eq!(
            (tall.build_volume.x_mm, tall.build_volume.z_mm),
            (300.0, 600.0)
        );
        assert_eq!(
            scan.preset("Lost").unwrap().printer,
            Err(Refusal::MissingParent {
                parent: "Gone 0.4 nozzle".into()
            })
        );
    }

    #[test]
    fn reads_the_binary_file_of_version_2_5() {
        let folder = Folder::new();
        folder
            .write(
                "OrcaSlicer.conf",
                conf("default", &[("Acme", "Acme One", "0.4")]),
            )
            .write("system/Acme.opc", acme_cache("02.05.00.00", 260.0))
            .write(
                "user/default/machine/Workshop.json",
                r#"{ "inherits": "Acme One 0.4 nozzle" }"#,
            );
        let scan = folder.scan();
        assert_eq!(scan.problems, []);
        assert_eq!(
            names(&scan),
            [
                ("Workshop", true, "Acme Inc"),
                ("Acme One 0.4 nozzle", false, "Acme Inc"),
            ]
        );
        assert_eq!(height(&scan, "Workshop"), 260.0);
    }

    #[test]
    fn the_newer_of_the_json_and_the_binary_file_counts() {
        let folder = Folder::new();
        folder.write("OrcaSlicer.conf", conf("", &[("Acme", "Acme One", "0.4")]));
        acme(&folder, "02.04.00.10", "240");
        let name = "Acme One 0.4 nozzle";
        for (version, expected) in [
            ("02.04.00.9", 240.0),
            ("02.04.00.10", 260.0),
            ("02.05.00.00", 260.0),
        ] {
            folder.write("system/Acme.opc", acme_cache(version, 260.0));
            assert_eq!(height(&folder.scan(), name), expected, "{version}");
        }
        // A binary file that does not read leaves the JSON files.
        let mut newer = acme_cache("02.06.00.00", 260.0);
        newer[4] = 3;
        folder.write("system/Acme.opc", newer);
        let scan = folder.scan();
        assert_eq!(height(&scan, name), 240.0);
        assert_eq!(scan.problems.len(), 1);
        assert!(scan.problems[0].file.ends_with("Acme.opc"));
        assert!(scan.problems[0].detail.contains("layout version 3"));
        // And a broken index leaves the binary file.
        folder
            .write("system/Acme.json", "{")
            .write("system/Acme.opc", acme_cache("1", 260.0));
        let scan = folder.scan();
        assert_eq!(height(&scan, name), 260.0);
        assert!(scan.problems[0].file.ends_with("Acme.json"));
    }

    #[test]
    fn a_users_preset_stays_with_its_vendor() {
        let folder = Folder::new();
        folder.write("OrcaSlicer.conf", conf("", &[]));
        // Both vendors have an `fdm_common`, as OrcaSlicer's do.
        for (vendor, height) in [("Aaa", "100"), ("Zzz", "300")] {
            folder
                .write(
                    &format!("system/{vendor}.json"),
                    serde_json::json!({ "name": vendor, "version": "1", "machine_list": [
                        { "name": "fdm_common", "sub_path": "common.json" },
                        { "name": format!("{vendor} One"), "sub_path": "one.json" },
                    ] })
                    .to_string(),
                )
                .write(
                    &format!("system/{vendor}/common.json"),
                    serde_json::json!({
                        "name": "fdm_common",
                        "printable_area": ["0x0", "200x0", "200x200", "0x200"],
                        "printable_height": height,
                        "nozzle_diameter": ["0.4"],
                    })
                    .to_string(),
                )
                .write(
                    &format!("system/{vendor}/one.json"),
                    serde_json::json!({
                        "name": format!("{vendor} One"),
                        "inherits": "fdm_common",
                        "instantiation": "true",
                    })
                    .to_string(),
                );
        }
        folder.write(
            "user/default/machine/Mine.json",
            r#"{ "inherits": "Zzz One" }"#,
        );
        let scan = folder.scan();
        assert_eq!(names(&scan), [("Mine", true, "Zzz")]);
        assert_eq!(height(&scan, "Mine"), 300.0);
    }

    #[test]
    fn an_added_printer_that_does_not_resolve_is_still_listed() {
        let folder = Folder::new();
        folder.write(
            "OrcaSlicer.conf",
            conf("", &[("Acme", "Acme One", "0.4;0.6")]),
        );
        acme(&folder, "1", "tall");
        let scan = folder.scan();
        // The 0.6 mm preset takes its model from the 0.4 mm one.
        for name in ["Acme One 0.4 nozzle", "Acme One 0.6 nozzle"] {
            let refusal = scan.preset(name).unwrap().printer.clone().unwrap_err();
            assert!(refusal.to_string().contains("printable_height"), "{name}");
        }
        assert_eq!(scan.problems, []);

        // Without its parent, nothing says which printer the 0.6 mm one is.
        folder.write("system/Acme/machine/one-4.json", "{");
        let scan = folder.scan();
        assert_eq!(names(&scan), []);
        let detail = |file: &str| {
            let mut problems = scan.problems.iter();
            let problem = problems.find(|p| p.file.replace('\\', "/") == file);
            problem.map(|p| p.detail.as_str()).unwrap_or_default()
        };
        assert!(detail("system/Acme.json").contains("Acme One 0.6 nozzle"));
        assert!(!detail("system/Acme/machine/one-4.json").is_empty());
    }

    #[test]
    fn a_broken_file_hides_only_its_own_printers() {
        let folder = Folder::new();
        folder.write(
            "OrcaSlicer.conf",
            conf(
                "",
                &[("Acme", "Acme One", "0.4;0.6"), ("Acme", "Acme Two", "0.4")],
            ),
        );
        acme(&folder, "1", "250");
        folder
            .write("system/Acme/machine/one-6.json", "not json")
            .write(
                "system/Acme/machine/two.json",
                r#"{ "name": "Acme Two 0.4 nozzle", "inherits": "gone", "instantiation": "true",
                     "printer_model": "Acme Two", "printer_variant": "0.4" }"#,
            )
            .write("system/Broken.json", "[")
            .write("user/default/machine/Half.json", "{ \"inherits\"")
            .write("user/default/machine/List.json", "[]")
            .write(
                "user/default/machine/Odd.json",
                r#"{ "inherits": "Acme One 0.4 nozzle", "printable_height": "tall" }"#,
            );
        let scan = folder.scan();
        assert_eq!(
            names(&scan),
            [
                ("Odd", true, "Acme Inc"),
                ("Acme One 0.4 nozzle", false, "Acme Inc"),
                ("Acme Two 0.4 nozzle", false, "Acme Inc"),
            ]
        );
        let refusal = |name| scan.preset(name).unwrap().printer.clone().unwrap_err();
        assert!(refusal("Odd").to_string().contains("printable_height"));
        assert_eq!(
            refusal("Acme Two 0.4 nozzle"),
            Refusal::MissingParent {
                parent: "gone".into()
            }
        );
        let mut files: Vec<String> = scan
            .problems
            .iter()
            .map(|p: &Problem| p.file.replace('\\', "/"))
            .collect();
        files.sort();
        assert_eq!(
            files,
            [
                "system/Acme/machine/one-6.json",
                "system/Broken.json",
                "user/default/machine/Half.json",
                "user/default/machine/List.json",
            ]
        );
    }

    #[test]
    fn no_path_in_a_file_leads_out_of_the_folder() {
        let folder = Folder::new();
        folder
            .write(
                "orca/OrcaSlicer.conf",
                conf("../../secret", &[("Acme", "Acme One", "0.4")]),
            )
            .write("secret/machine/Mine.json", "{}")
            .write("orca/user/default/machine/Default.json", "{}")
            .write(
                "orca/system/Acme.json",
                r#"{ "name": "Acme", "machine_list": [
                     { "name": "a", "sub_path": "../../../secret/machine/Mine.json" },
                     { "name": "b", "sub_path": "" }, { "name": "c" } ] }"#,
            );
        let scan = scan_folder(Slicer::OrcaSlicer, &folder.0.path().join("orca"));
        assert_eq!(names(&scan), [("Default", true, "")]);
        assert_eq!(scan.problems.len(), 3);
        assert!(scan.problems.iter().all(|p| p.detail.contains("leads out")));
    }

    #[test]
    fn settings_that_do_not_read_leave_the_users_presets() {
        let folder = Folder::new();
        folder.write(
            "user/default/machine/Homemade.json",
            r#"{ "printable_height": 300, "nozzle_diameter": [0.4],
                 "printable_area": "0x0,300x0,300x300,0x300" }"#,
        );
        for bad in ["", "{ \"app\": "] {
            folder.write("OrcaSlicer.conf", bad);
            let scan = folder.scan();
            assert_eq!(names(&scan), [("Homemade", true, "")]);
            assert_eq!(height(&scan, "Homemade"), 300.0);
            assert_eq!(scan.problems.len(), 1);
            assert_eq!(scan.problems[0].file, "OrcaSlicer.conf");
        }
    }
}

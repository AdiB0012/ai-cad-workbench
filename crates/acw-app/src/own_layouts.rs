//! The user's own layouts to start from (F-413; architecture, "Layouts to
//! start from"): files in the folder [`FOLDER`] of the app-data folder, so
//! they stay on this computer and through an update.
//!
//! They are read again each time the window asks, so one that the user puts
//! there or takes away by hand counts at once. One that no project can start
//! from is shown with the reason. The window names a file by its name, which
//! is looked up among those in the folder and never made a path (F-810).

use std::fs;
use std::io::{ErrorKind, Read as _};
use std::path::{Path, PathBuf};
use std::sync::PoisonError;

use acw_core::ProjectState;
use acw_rules::component::Component;
use acw_tools::layouts::{self, Offer, SharedLayouts, file::File};
use acw_tools::tools::add_ready_part::Language;
use serde::Serialize;

use crate::workbench::Failure;

/// The folder of the files, in the app-data folder.
pub const FOLDER: &str = "layouts";

/// What a layout's file ends with.
const ENDING: &str = "toml";

/// The most a file holds: ten times what the app's own do.
const MAX_BYTES: u64 = 256 * 1024;

/// What a new project can start from.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Offered {
    /// The app's layouts, then the user's.
    pub layouts: Vec<Choice>,
    /// The user's files that no project can start from.
    pub unusable: Vec<Unusable>,
}

/// One layout to start from.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Choice {
    #[serde(flatten)]
    pub offer: Offer,
    /// The name of the user's file it comes from. `None` for one of the app's.
    pub file: Option<String>,
}

/// A file of the user's that is no layout.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Unusable {
    pub file: String,
    pub why: String,
}

/// The user's own layouts.
#[derive(Debug, Default)]
pub struct OwnLayouts {
    /// `None` while the app has no app-data folder.
    folder: Option<PathBuf>,
    /// Those a project can start from, as the tools see them.
    usable: SharedLayouts,
}

/// A file in the folder.
struct Found {
    path: PathBuf,
    name: String,
    layout: Result<File, String>,
}

impl OwnLayouts {
    /// Keeps the files in the app-data folder `data`.
    pub fn set_data_folder(&mut self, data: &Path) {
        self.folder = Some(data.join(FOLDER));
    }

    /// What the tools read them from.
    pub fn shared(&self) -> SharedLayouts {
        SharedLayouts::clone(&self.usable)
    }

    /// What a project like `model` can start from, with the texts in
    /// `language`.
    pub fn offered(
        &self,
        language: Language,
        model: &ProjectState,
        library: &[Component],
    ) -> Result<Offered, Failure> {
        let builtin = layouts::offers(language, model, library)
            .map_err(|err| Failure::new("layout", err.message.clone()))?;
        let mut offered = Offered {
            layouts: builtin
                .into_iter()
                .map(|offer| Choice { offer, file: None })
                .collect(),
            unusable: Vec::new(),
        };
        let mut usable: Vec<File> = Vec::new();
        for found in self.found()? {
            let offer = found.layout.and_then(|layout| {
                let taken = usable.iter().any(|other| other.id == layout.id);
                if taken || layouts::is_builtin(&layout.id) {
                    return Err(layouts::taken(&layout.id));
                }
                let offer = layouts::offer(&layout, language, model, library)
                    .map_err(|err| err.message.clone())?;
                usable.push(layout);
                Ok(offer)
            });
            match offer {
                Ok(offer) => offered.layouts.push(Choice {
                    offer,
                    file: Some(found.name),
                }),
                Err(why) => offered.unusable.push(Unusable {
                    file: found.name,
                    why,
                }),
            }
        }
        *self.usable.write().unwrap_or_else(PoisonError::into_inner) = usable;
        Ok(offered)
    }

    /// Adds the layout `text` and answers its id. It takes the place of the
    /// user's layout with the same id, so an edited file can be added again.
    /// No other file is written over, whatever it is called.
    pub fn add(
        &self,
        text: &str,
        model: &ProjectState,
        library: &[Component],
    ) -> Result<String, Failure> {
        let layout = layouts::read_own(text, model, library).map_err(refused)?;
        let folder = self.folder.as_ref().ok_or_else(|| {
            Failure::new(
                "io",
                "the system gives the app no app-data folder to keep it in",
            )
        })?;
        let is_it = |found: &Found| found.layout.as_ref().is_ok_and(|one| one.id == layout.id);
        let there = self.found()?.into_iter().find(is_it);
        let path = there.map_or_else(|| free_name(folder, &layout.id), |found| found.path);
        fs::create_dir_all(folder).map_err(|err| Failure::new("io", err.to_string()))?;
        acw_store::files::write_atomic(&path, text)?;
        Ok(layout.id)
    }

    /// Removes the user's file `name`. A project that started from it keeps
    /// what it has.
    pub fn remove(&self, name: &str) -> Result<(), Failure> {
        let found = self.found()?.into_iter().find(|found| found.name == name);
        let found = found.ok_or_else(|| {
            Failure::new(
                "layout_unknown",
                format!("no layout file is called {name:?}"),
            )
        })?;
        fs::remove_file(&found.path).map_err(|err| Failure::new("io", err.to_string()))
    }

    /// The files in the folder, by name.
    fn found(&self) -> Result<Vec<Found>, Failure> {
        let Some(folder) = &self.folder else {
            return Ok(Vec::new());
        };
        let entries = match fs::read_dir(folder) {
            Ok(entries) => entries,
            // Nobody has added one yet.
            Err(err) if err.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => return Err(Failure::new("io", err.to_string())),
        };
        let mut found: Vec<Found> = entries
            .filter_map(|entry| Some(entry.ok()?.path()))
            .filter(|path| {
                let ending = path.extension();
                ending.is_some_and(|ending| ending.eq_ignore_ascii_case(ENDING)) && path.is_file()
            })
            .map(|path| Found {
                name: path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into(),
                layout: read(&path)
                    .map_err(|failure| failure.detail)
                    .and_then(|text| File::read(&text)),
                path,
            })
            .collect();
        found.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(found)
    }
}

/// A path in `folder` that nothing has yet, for the layout `id`. Its name is
/// not the bare id, since Windows keeps some, such as `con`, for devices.
fn free_name(folder: &Path, id: &str) -> PathBuf {
    let first = std::iter::once(format!("layout_{id}.{ENDING}"));
    let more = (2..).map(|n| format!("layout_{id}_{n}.{ENDING}"));
    let mut paths = first.chain(more).map(|name| folder.join(name));
    paths
        .find(|path| path.symlink_metadata().is_err())
        .expect("the numbers do not end")
}

/// The text of the file at `path`.
pub fn read(path: &Path) -> Result<String, Failure> {
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|file| file.take(MAX_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|err| Failure::new("io", err.to_string()))?;
    if bytes.len() as u64 > MAX_BYTES {
        let most = MAX_BYTES / 1024;
        return Err(refused(format!("a layout file has {most} KB at most")));
    }
    String::from_utf8(bytes).map_err(|_| refused("it is no text file in UTF-8".into()))
}

fn refused(why: String) -> Failure {
    Failure::new("layout_file", why)
}

#[cfg(test)]
mod tests {
    use acw_tools::tools::start_layout::StartLayoutInput;
    use serde_json::json;
    use tempfile::TempDir;

    use super::*;
    use crate::workbench::Workbench;

    const AT: &str = "2026-12-28T08:00:00Z";

    /// A small layout of a user's: one language, no sources, sizes of theirs.
    const CART: &str = r#"
        schema_version = 1
        id = "cart"
        name = "Garden cart"
        about = "A plate with the battery in the middle."
        design = "Mine"
        one_to = 1

        [[parameters]]
        id = "plate_l"
        value = "300 mm"
        why = "Fits the shelf"

        [[parameters]]
        id = "bay_l"
        value = "{battery.length} + 2 * {fit.loose}"
        why = "Room for {battery.name}"

        [skeleton.bay]
        kind = "plane"
        plane = "XY"
        offset = "10 mm"

        [[slots]]
        id = "battery"
        name = "Battery"
        kinds = ["battery"]
        proposed = "gens-ace-redline-2s-5000"
        on = { skeleton = "bay" }

        [[rules]]
        id = "short"
        text = "The battery fits on the plate."
        checks = [{ kind = "size", value = "bay_l", most = "plate_l" }]

        [[picture]]
        kind = "slot"
        slot = "battery"
        at = ["0 mm", "0 mm"]
        size = ["bay_l", "50 mm"]
    "#;

    fn bench(dir: &TempDir) -> Workbench {
        let mut wb = Workbench::new();
        wb.set_layouts_folder(dir.path());
        wb
    }

    /// The ids of the user's layouts, each with its file, and the files that
    /// are none.
    fn own(wb: &Workbench) -> (Vec<(String, String)>, Vec<Unusable>) {
        let offered = wb.layouts_offered(Language::De).unwrap();
        assert_eq!(offered.layouts[0].file, None);
        let own = offered.layouts.into_iter();
        let own = own.filter_map(|one| Some((one.offer.id, one.file?)));
        (own.collect(), offered.unusable)
    }

    /// F-413: a user's layout is offered beside the app's, a project starts
    /// from it, and it can be taken away again.
    #[test]
    fn a_layout_of_the_user_starts_a_project() {
        let dir = TempDir::new().unwrap();
        let mut wb = bench(&dir);
        assert_eq!(own(&wb), (vec![], vec![]));
        assert_eq!(wb.layout_add(CART).unwrap(), "cart");
        let file = "layout_cart.toml".to_string();
        assert_eq!(own(&wb), (vec![("cart".into(), file.clone())], vec![]));

        let start = StartLayoutInput {
            layout: serde_json::from_value(json!("cart")).unwrap(),
            language: Some(Language::De),
        };
        let folder = dir.path().join("project");
        wb.create_from(&folder, &start, "Start", AT).unwrap();
        wb.publish();
        let snapshot = serde_json::to_value(wb.snapshot().slices).unwrap();
        assert_eq!(snapshot["layout"]["name"], "Garden cart");
        assert_eq!(snapshot["layout"]["rules"][0]["miss"], json!(null));
        // Its sizes come from the library and the fit table all the same.
        let sizes = snapshot["parameters"].as_array().unwrap();
        let bay = sizes.iter().find(|one| one["name"] == "bay_l").unwrap();
        assert!(
            bay["expression"]
                .as_str()
                .unwrap()
                .starts_with("139 mm + 2 * "),
            "{bay}"
        );

        // The same id again is the edited file, not a second layout.
        wb.layout_add(&CART.replace("Garden cart", "Long cart"))
            .unwrap();
        let offered = wb.layouts_offered(Language::En).unwrap();
        assert_eq!(offered.layouts.last().unwrap().offer.name, "Long cart");
        assert_eq!(own(&wb).0.len(), 1);

        wb.layout_remove(&file).unwrap();
        assert_eq!(own(&wb), (vec![], vec![]));
        assert_eq!(wb.layout_remove(&file).unwrap_err().code, "layout_unknown");
    }

    /// What cannot start a project is refused with the reason, and nothing is
    /// kept of it.
    #[test]
    fn a_file_that_is_no_layout_is_refused() {
        let dir = TempDir::new().unwrap();
        let wb = bench(&dir);
        let long = "a".repeat(65);
        for (from, to, problem) in [
            ("schema_version = 1", "schema_version = 9", "its version 9"),
            ("id = \"cart\"", "id = \"../cart\"", "is no id"),
            (
                "id = \"cart\"",
                &format!("id = \"{long}\""),
                "64 characters",
            ),
            ("id = \"cart\"", "id = \"rc_car\"", "\"rc_car\" already"),
            ("one_to = 1", "one_to = 0", "no scale"),
            (
                "one_to = 1",
                "one_to = 1\nspeed = 3",
                "line 8: unknown field",
            ),
            ("name = \"Battery\"", "name = 3", "a text takes a string"),
            (
                "\"300 mm\"",
                "\"100 mm\"",
                "its rule \"short\" does not hold",
            ),
            ("gens-ace-redline-2s-5000", "no-such", "no component"),
            ("{battery.length}", "{motor.length}", "stands for nothing"),
            ("slot = \"battery\"", "", "picture"),
            (
                "skeleton = \"bay\"",
                "skeleton = \"nowhere\"",
                "no such element",
            ),
            ("offset = \"10 mm\"", "offset = \"no_such\"", "no_such"),
            (
                "[[slots]]",
                "[interfaces.foot]\non = { skeleton = \"nowhere\" }\n\
                 outline = { circle = { d = \"plate_l\" } }\n[[slots]]",
                "has no \"nowhere\"",
            ),
        ] {
            assert!(CART.contains(from), "{from}");
            let failure = wb.layout_add(&CART.replacen(from, to, 1)).unwrap_err();
            assert_eq!(failure.code, "layout_file");
            assert!(failure.detail.contains(problem), "{}", failure.detail);
        }
        assert_eq!(own(&wb), (vec![], vec![]));
        assert!(!dir.path().join(FOLDER).exists());
    }

    /// A file the user put there by hand counts too. One that is no layout is
    /// named with the reason, hides no other one, and can be removed.
    #[test]
    fn the_folder_is_read_again_each_time() {
        let dir = TempDir::new().unwrap();
        let wb = bench(&dir);
        let folder = dir.path().join(FOLDER);
        fs::create_dir_all(folder.join("deep.toml")).unwrap();
        fs::write(folder.join("notes.txt"), CART).unwrap();
        fs::write(folder.join("a.TOML"), CART).unwrap();
        fs::write(folder.join("b.toml"), CART).unwrap();
        fs::write(folder.join("c.toml"), b"name = \"\xff\"").unwrap();
        fs::write(folder.join("d.toml"), vec![b'#'; 256 * 1024 + 1]).unwrap();
        let (usable, unusable) = own(&wb);
        assert_eq!(usable, [("cart".into(), "a.TOML".into())]);
        let reasons: Vec<(&str, &str)> = unusable
            .iter()
            .map(|one| (one.file.as_str(), one.why.as_str()))
            .collect();
        let [("b.toml", twice), ("c.toml", bytes), ("d.toml", large)] = reasons[..] else {
            panic!("{reasons:?}");
        };
        assert!(twice.contains("\"cart\" already"), "{twice}");
        assert!(bytes.contains("UTF-8"), "{bytes}");
        assert!(large.contains("256 KB"), "{large}");
        // Its file keeps the name the user gave it.
        wb.layout_add(&CART.replace("Mine", "Ours")).unwrap();
        assert!(
            fs::read_to_string(folder.join("a.TOML"))
                .unwrap()
                .contains("Ours")
        );
        for name in ["b.toml", "c.toml", "d.toml"] {
            wb.layout_remove(name).unwrap();
        }
        assert_eq!(own(&wb).1, []);
        // Only a name from the list is one: nothing else is ever removed.
        fs::write(dir.path().join("library.toml"), CART).unwrap();
        for name in ["../library.toml", "notes.txt", "deep.toml", ""] {
            assert_eq!(wb.layout_remove(name).unwrap_err().code, "layout_unknown");
        }
    }

    /// The app may hold the only copy of a layout, so a file that is no longer
    /// what its name says is never written over.
    #[test]
    fn another_file_is_never_written_over() {
        let dir = TempDir::new().unwrap();
        let wb = bench(&dir);
        let file = |name: &str| dir.path().join(FOLDER).join(name);
        wb.layout_add(CART).unwrap();
        // The user edits the copy: once it is a layout of its own, once it is
        // half done.
        let boat = CART.replace("id = \"cart\"", "id = \"boat\"");
        for (edited, usable) in [(boat.as_str(), 2), ("half done", 1)] {
            fs::write(file("layout_cart.toml"), edited).unwrap();
            wb.layout_add(CART).unwrap();
            let kept = fs::read_to_string(file("layout_cart.toml")).unwrap();
            assert_eq!(kept, edited);
            assert_eq!(own(&wb).0.len(), usable);
            assert!(
                own(&wb)
                    .0
                    .contains(&("cart".into(), "layout_cart_2.toml".into()))
            );
        }
        // Without a file of its own again, it takes the next name.
        fs::write(file("layout_cart_2.toml"), "half done too").unwrap();
        wb.layout_add(CART).unwrap();
        assert!(file("layout_cart_3.toml").is_file());
    }

    /// Without an app-data folder the app's own layouts still start a project.
    #[test]
    fn without_a_folder_nothing_is_kept() {
        let wb = Workbench::new();
        assert_eq!(own(&wb), (vec![], vec![]));
        assert_eq!(wb.layout_add(CART).unwrap_err().code, "io");
    }
}

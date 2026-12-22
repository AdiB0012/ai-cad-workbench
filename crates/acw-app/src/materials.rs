//! The materials as Settings shows them (F-502): the built-in ones, the
//! user's edits of them and the materials the user added, each with the
//! sources of its values.
//!
//! The library database (`acw-store`) keeps the user's materials, and the
//! rules engine (`acw-rules`) decides what a row means and which values
//! still cite a source. The window sends a material's values and gets the
//! list back as the materials slice; it never names a source itself.

use std::sync::OnceLock;

use acw_rules::{Entry, Material, Origin, Source, Values, catalog, edit};
use acw_store::{Library, MaterialRow};
use serde::Serialize;

use crate::workbench::Failure;

/// The materials slice.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MaterialsView {
    /// The built-in materials in the order of F-502, then the user's, by
    /// name.
    pub materials: Vec<MaterialView>,
    /// Whether the library database is open and its rows can be read, so
    /// edits can be kept.
    pub editable: bool,
    /// Why the library database could not be opened or read, until it
    /// can. The built-in materials show all the same.
    pub error: Option<Failure>,
}

impl Default for MaterialsView {
    /// The built-in materials before the library opens: what a new
    /// workbench shows. They are read once.
    fn default() -> Self {
        static BUILT_IN: OnceLock<MaterialsView> = OnceLock::new();
        BUILT_IN.get_or_init(|| Materials::new().view()).clone()
    }
}

/// One material.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MaterialView {
    pub id: String,
    pub origin: Origin,
    /// Its values; `None` when the library's row cannot be read.
    pub values: Option<Values>,
    /// Where each group of values comes from; `None` with `values`.
    pub sources: Option<GroupSources>,
    /// For a material the user added: the id of the built-in material
    /// whose fit tables it builds with, the one it was copied from (owner
    /// decision on ACW-54). `None` for the others, and with `values`.
    pub fit_material: Option<String>,
    /// Why the library's row cannot be read.
    pub error: Option<String>,
}

/// The sources of each group of values. An empty list means the user
/// entered the values.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GroupSources {
    pub density: Vec<Source>,
    pub strength: Vec<Source>,
    pub heat_limit: Vec<Source>,
    pub shrinkage: Vec<Source>,
    pub min_wall: Vec<Source>,
}

impl GroupSources {
    fn of(m: &Material) -> Self {
        let sources = |cite: &[String]| -> Vec<Source> {
            cite.iter()
                .filter_map(|key| m.sources.get(key).cloned())
                .collect()
        };
        Self {
            density: sources(&m.density.cite),
            strength: sources(&m.strength.cite),
            heat_limit: m
                .heat_limit
                .as_ref()
                .map_or_else(Vec::new, |h| sources(&h.cite)),
            shrinkage: m
                .shrinkage
                .as_ref()
                .map_or_else(Vec::new, |s| sources(&s.cite)),
            min_wall: sources(&m.min_wall.cite),
        }
    }
}

/// The materials and the library database that keeps the user's.
#[derive(Debug)]
pub struct Materials {
    /// The library, once the app has opened it.
    library: Option<Library>,
    /// Why the library could not be opened or read.
    error: Option<Failure>,
    /// The list, as the library's rows last gave it.
    entries: Vec<Entry>,
}

impl Default for Materials {
    fn default() -> Self {
        Self::new()
    }
}

impl Materials {
    /// The built-in materials alone, until the library is open.
    pub fn new() -> Self {
        let mut materials = Self {
            library: None,
            error: None,
            entries: Vec::new(),
        };
        materials.reload();
        materials
    }

    /// Every material that can be read, with the user's values: what a
    /// manufacturing target can take (F-800).
    pub fn readable(&self) -> Vec<Material> {
        self.entries
            .iter()
            .filter_map(|entry| entry.material.clone().ok())
            .collect()
    }

    /// Takes in the library the app opened, or why it could not.
    pub fn set_library(&mut self, opened: Result<Library, Failure>) {
        match opened {
            Ok(library) => {
                self.library = Some(library);
                self.error = None;
            }
            Err(failure) => {
                self.library = None;
                self.error = Some(failure);
            }
        }
        self.reload();
    }

    /// The slice.
    pub fn view(&self) -> MaterialsView {
        MaterialsView {
            materials: self
                .entries
                .iter()
                .map(|e| MaterialView {
                    id: e.id.clone(),
                    origin: e.origin,
                    values: e.material.as_ref().ok().map(Material::values),
                    sources: e.material.as_ref().ok().map(GroupSources::of),
                    fit_material: e
                        .material
                        .as_ref()
                        .ok()
                        .and_then(|m| m.fit_material.clone()),
                    error: e.material.as_ref().err().map(ToString::to_string),
                })
                .collect(),
            // A list without the rows it could not read takes no edit.
            editable: self.library.is_some() && self.error.is_none(),
            error: self.error.clone(),
        }
    }

    /// Saves the user's `values` for the material `id`. An edit that gives
    /// a built-in material back its own values removes the edit.
    pub fn save(&mut self, id: &str, values: Values) -> Result<(), Failure> {
        self.ready_to_write()?;
        let builtin = acw_rules::builtin_material(id).map_err(invalid)?;
        let entry = self.entry(id)?;
        // An edit that cannot be read starts again from the built-in
        // material; a material the user added has nothing to start from.
        let current = match (&entry.material, &builtin) {
            (Ok(material), _) => material.clone(),
            (Err(_), Some(material)) => material.clone(),
            (Err(err), None) => {
                return Err(Failure::new(
                    "material_unreadable",
                    format!("{err}; remove it and add it again"),
                ));
            }
        };
        let material = edit::edited(&current, builtin.as_ref(), values).map_err(invalid)?;
        let library = self.library()?;
        if builtin.as_ref() == Some(&material) {
            library.remove_material(id)?;
        } else {
            library.save_material(&row(&material)?)?;
        }
        self.reload();
        Ok(())
    }

    /// Adds a copy of the material `from` named `name`, and answers the new
    /// material's id.
    pub fn add(&mut self, from: &str, name: &str) -> Result<String, Failure> {
        self.ready_to_write()?;
        let source = match &self.entry(from)?.material {
            Ok(material) => material.clone(),
            Err(err) => return Err(Failure::new("material_unreadable", err.to_string())),
        };
        let id = edit::new_id(name, |id| self.entries.iter().any(|e| e.id == id));
        let material = edit::copied(&source, id.clone(), name).map_err(invalid)?;
        self.library()?.save_material(&row(&material)?)?;
        self.reload();
        Ok(id)
    }

    /// Removes the user's material `id`: the edit of a built-in material,
    /// which then has its built-in values again, or a material the user
    /// added.
    pub fn remove(&mut self, id: &str) -> Result<(), Failure> {
        self.ready_to_write()?;
        if self.entry(id)?.origin == Origin::BuiltIn {
            return Err(Failure::new(
                "material_builtin",
                format!("{id} is a built-in material without an edit"),
            ));
        }
        self.library()?.remove_material(id)?;
        self.reload();
        Ok(())
    }

    fn entry(&self, id: &str) -> Result<&Entry, Failure> {
        self.entries.iter().find(|e| e.id == id).ok_or_else(|| {
            Failure::new("material_unknown", format!("no material has the id {id:?}"))
        })
    }

    /// Makes sure the list shows every row before a change: a change made
    /// while the rows could not be read could overwrite one the user does
    /// not see. After a failed read it reads again once.
    fn ready_to_write(&mut self) -> Result<(), Failure> {
        if self.library.is_some() && self.error.is_some() {
            self.reload();
        }
        if self.library.is_none() || self.error.is_some() {
            return Err(self.unavailable());
        }
        Ok(())
    }

    fn library(&self) -> Result<&Library, Failure> {
        self.library.as_ref().ok_or_else(|| self.unavailable())
    }

    /// The library database for another table, or why it is not open. It
    /// also keeps the fit calibrations (F-501), so the app holds one
    /// connection to it. Whether the materials' rows can be read does not
    /// matter here: the other table is read on its own.
    pub fn shared_library(&self) -> Result<&Library, &str> {
        self.library.as_ref().ok_or_else(|| self.why_closed())
    }

    /// Whether the app has opened the library, or failed to.
    pub fn library_answered(&self) -> bool {
        self.library.is_some() || self.error.is_some()
    }

    /// Why a change cannot be kept: the library is not open, or its rows
    /// cannot be read.
    fn unavailable(&self) -> Failure {
        Failure::new(
            "library_unavailable",
            format!(
                "the library database cannot keep materials: {}",
                self.why_closed()
            ),
        )
    }

    fn why_closed(&self) -> &str {
        self.error
            .as_ref()
            .map_or("the app has not opened it yet", |f| f.detail.as_str())
    }

    /// Reads the list again from the built-in materials and the library's
    /// rows.
    fn reload(&mut self) {
        let rows = match self.library.as_ref().map(Library::materials) {
            Some(Ok(rows)) => {
                self.error = None;
                rows
            }
            Some(Err(err)) => {
                self.error = Some(err.into());
                Vec::new()
            }
            // Without a library, why it did not open stays.
            None => Vec::new(),
        };
        match catalog(rows.iter().map(|r| (r.id.as_str(), r.toml.as_str()))) {
            Ok(entries) => self.entries = entries,
            Err(err) => {
                // A built-in material that does not read is a broken
                // build, which the tests rule out.
                self.entries = Vec::new();
                self.error = Some(invalid(err));
            }
        }
    }
}

/// A material as the library keeps it.
fn row(material: &Material) -> Result<MaterialRow, Failure> {
    Ok(MaterialRow {
        id: material.id.clone(),
        toml: material.to_toml().map_err(invalid)?,
    })
}

fn invalid(err: acw_rules::Error) -> Failure {
    Failure::new("material_invalid", err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open() -> Materials {
        let mut materials = Materials::new();
        materials.set_library(Ok(Library::in_memory().unwrap()));
        materials
    }

    fn values(m: &Materials, id: &str) -> Values {
        m.view()
            .materials
            .into_iter()
            .find(|v| v.id == id)
            .and_then(|v| v.values)
            .unwrap()
    }

    fn view_of(m: &Materials, id: &str) -> MaterialView {
        m.view().materials.into_iter().find(|v| v.id == id).unwrap()
    }

    #[test]
    fn before_the_library_opens_the_built_in_materials_show() {
        let mut m = Materials::new();
        let view = m.view();
        assert_eq!(view, MaterialsView::default());
        assert_eq!(view.materials.len(), 7);
        assert_eq!(view.error, None);
        assert!(!view.editable);
        let pla = &view.materials[0];
        assert_eq!(pla.origin, Origin::BuiltIn);
        let sources = pla.sources.as_ref().unwrap();
        assert!(!sources.density.is_empty());
        assert!(
            sources.shrinkage.is_empty(),
            "PLA has no published shrinkage"
        );
        assert!(
            sources.min_wall[0]
                .url
                .starts_with("https://help.prusa3d.com/")
        );
        let err = m.save("pla", values(&m, "pla")).unwrap_err();
        assert_eq!(err.code, "library_unavailable");
        assert!(
            err.detail.contains("has not opened it yet"),
            "{}",
            err.detail
        );
    }

    #[test]
    fn a_library_that_does_not_open_says_why_and_refuses_edits() {
        let mut m = Materials::new();
        m.set_library(Err(Failure::new(
            "library",
            "library.sqlite3: file is not a database",
        )));
        let view = m.view();
        assert_eq!(view.materials.len(), 7);
        assert_eq!(view.error.as_ref().unwrap().code, "library");
        assert!(!view.editable);
        let err = m.add("pla", "Mine").unwrap_err();
        assert_eq!(err.code, "library_unavailable");
        assert!(
            err.detail.contains("file is not a database"),
            "{}",
            err.detail
        );
    }

    #[test]
    fn an_edit_shows_which_values_are_the_users() {
        let mut m = open();
        assert!(m.view().editable);
        let mut v = values(&m, "petg");
        v.density_g_per_cm3 = 1.27;
        m.save("petg", v).unwrap();
        let petg = view_of(&m, "petg");
        assert_eq!(petg.origin, Origin::Edited);
        assert_eq!(petg.values.unwrap().density_g_per_cm3, 1.27);
        let sources = petg.sources.unwrap();
        assert!(sources.density.is_empty());
        assert!(!sources.strength.is_empty());
        // The edit lasts in the library.
        let rows = m.library.as_ref().unwrap().materials().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "petg");
    }

    #[test]
    fn the_built_in_values_saved_again_remove_the_edit() {
        let mut m = open();
        let original = values(&m, "asa");
        let mut v = original.clone();
        v.min_wall_perimeters = 3;
        m.save("asa", v).unwrap();
        assert_eq!(view_of(&m, "asa").origin, Origin::Edited);
        m.save("asa", original).unwrap();
        assert_eq!(view_of(&m, "asa").origin, Origin::BuiltIn);
        assert!(m.library.as_ref().unwrap().materials().unwrap().is_empty());
    }

    #[test]
    fn removing_an_edit_restores_the_built_in_material() {
        let mut m = open();
        let mut v = values(&m, "tpu");
        v.name = "TPU 95A".into();
        m.save("tpu", v).unwrap();
        m.remove("tpu").unwrap();
        let tpu = view_of(&m, "tpu");
        assert_eq!(tpu.origin, Origin::BuiltIn);
        assert_eq!(tpu.values.unwrap().name, "TPU");
        assert_eq!(m.remove("tpu").unwrap_err().code, "material_builtin");
    }

    #[test]
    fn an_added_material_is_a_copy_under_a_new_id() {
        let mut m = open();
        let id = m.add("pa-cf", "PA-CF (dry box)").unwrap();
        assert_eq!(id, "user-pa-cf-dry-box");
        let added = view_of(&m, &id);
        assert_eq!(added.origin, Origin::Added);
        assert_eq!(added.values.as_ref().unwrap().name, "PA-CF (dry box)");
        assert_eq!(
            added.values.unwrap().tensile_xy_mpa,
            values(&m, "pa-cf").tensile_xy_mpa
        );
        assert_eq!(added.sources, view_of(&m, "pa-cf").sources);
        assert_eq!(added.fit_material.as_deref(), Some("pa-cf"));
        assert_eq!(view_of(&m, "pa-cf").fit_material, None);
        // A copy of it builds with the same fit tables.
        let again = m.add(&id, "PA-CF (shelf)").unwrap();
        assert_eq!(view_of(&m, &again).fit_material.as_deref(), Some("pa-cf"));
        m.remove(&again).unwrap();
        // The same name again gets an id of its own.
        assert_eq!(
            m.add("pa-cf", "PA-CF (dry box)").unwrap(),
            "user-pa-cf-dry-box-2"
        );
        assert_eq!(m.view().materials.len(), 9);

        // It can be edited and removed.
        let mut v = values(&m, &id);
        v.based_on = "Own PA-CF".into();
        m.save(&id, v).unwrap();
        assert!(view_of(&m, &id).sources.unwrap().density.is_empty());
        m.remove(&id).unwrap();
        assert_eq!(m.view().materials.len(), 8);
    }

    #[test]
    fn refusals_name_the_reason() {
        let mut m = open();
        assert_eq!(m.add("nylon", "x").unwrap_err().code, "material_unknown");
        assert_eq!(m.add("pla", "  ").unwrap_err().code, "material_invalid");
        let mut v = values(&m, "pla");
        v.density_g_per_cm3 = -1.0;
        let err = m.save("pla", v).unwrap_err();
        assert_eq!(err.code, "material_invalid");
        assert!(err.detail.contains("density"), "{}", err.detail);
        assert_eq!(m.remove("user-none").unwrap_err().code, "material_unknown");
        assert_eq!(view_of(&m, "pla").origin, Origin::BuiltIn);
    }

    #[test]
    fn rows_that_cannot_be_read_stop_edits_until_they_can() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(acw_store::library::FILE_NAME);
        let mut m = Materials::new();
        m.set_library(Ok(Library::open(&file).unwrap()));
        let mut v = values(&m, "pla");
        v.density_g_per_cm3 = 1.3;
        m.save("pla", v).unwrap();

        // Another program takes the table away: the user's rows cannot be
        // read, so the list shows the built-in values without them.
        let other = rusqlite::Connection::open(&file).unwrap();
        other
            .execute_batch("ALTER TABLE materials RENAME TO kept")
            .unwrap();
        m.reload();
        let view = m.view();
        assert!(!view.editable);
        assert_eq!(view.error.as_ref().unwrap().code, "library");
        assert_eq!(view_of(&m, "pla").origin, Origin::BuiltIn);
        // A save would overwrite the edit the list does not show.
        let err = m.save("pla", values(&m, "pla")).unwrap_err();
        assert_eq!(err.code, "library_unavailable");
        assert!(err.detail.contains("no such table"), "{}", err.detail);
        assert_eq!(
            m.add("pla", "Mine").unwrap_err().code,
            "library_unavailable"
        );

        // Once the rows read again, the next change reads them first: the
        // edit is back, and edits go on.
        other
            .execute_batch("ALTER TABLE kept RENAME TO materials")
            .unwrap();
        let id = m.add("pla", "Mine").unwrap();
        assert_eq!(view_of(&m, &id).origin, Origin::Added);
        let pla = view_of(&m, "pla");
        assert_eq!(pla.origin, Origin::Edited);
        assert_eq!(
            pla.values.unwrap().density_g_per_cm3,
            1.3,
            "the hidden edit was kept"
        );
        assert!(m.view().editable);
        assert_eq!(m.view().error, None);
    }

    #[test]
    fn a_row_that_cannot_be_read_can_be_restored_or_removed() {
        let mut m = open();
        let library = m.library.as_ref().unwrap();
        for id in ["abs", "user-gone"] {
            library
                .save_material(&MaterialRow {
                    id: id.into(),
                    toml: "broken".into(),
                })
                .unwrap();
        }
        m.reload();
        let abs = view_of(&m, "abs");
        assert_eq!(abs.origin, Origin::Edited);
        assert_eq!(abs.values, None);
        assert!(abs.error.unwrap().contains("abs (library)"));
        let gone = view_of(&m, "user-gone");
        assert_eq!(gone.origin, Origin::Added);
        assert!(gone.error.is_some());

        // A broken edit starts again from the built-in material.
        let builtin = acw_rules::builtin_material("abs").unwrap().unwrap();
        let mut v = builtin.values();
        v.min_wall_perimeters = 4;
        m.save("abs", v).unwrap();
        assert_eq!(view_of(&m, "abs").values.unwrap().min_wall_perimeters, 4);
        // A broken added material can only go.
        let v = builtin.values();
        assert_eq!(
            m.save("user-gone", v).unwrap_err().code,
            "material_unreadable"
        );
        assert_eq!(
            m.add("user-gone", "x").unwrap_err().code,
            "material_unreadable"
        );
        m.remove("user-gone").unwrap();
        assert!(m.view().materials.iter().all(|v| v.error.is_none()));
    }

    #[test]
    fn an_added_material_kept_without_its_fit_material_shows_why_and_can_go() {
        // A row an earlier build kept, before added materials named the
        // built-in material whose fit tables they use.
        let mut m = open();
        let mut old = acw_rules::builtin_material("pla").unwrap().unwrap();
        old.id = "user-old-pla".into();
        let toml = old.to_toml().unwrap();
        assert!(!toml.contains("fit_material"));
        let library = m.library.as_ref().unwrap();
        library
            .save_material(&MaterialRow {
                id: old.id.clone(),
                toml,
            })
            .unwrap();
        m.reload();
        let kept = view_of(&m, "user-old-pla");
        assert_eq!(kept.origin, Origin::Added);
        assert_eq!((kept.values, kept.fit_material), (None, None));
        assert!(
            kept.error
                .as_deref()
                .unwrap()
                .contains("fit_material must name"),
            "{:?}",
            kept.error
        );
        // The others stay editable, and the row can go.
        assert!(m.view().editable);
        m.remove("user-old-pla").unwrap();
        assert!(m.view().materials.iter().all(|v| v.error.is_none()));
    }
}

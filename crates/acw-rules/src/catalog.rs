//! The materials the user sees (F-502): the built-in materials, each with
//! the user's edit where there is one, and the materials the user added.
//!
//! The library database keeps the user's materials as rows of an id and
//! the material's TOML. A row whose id is a built-in material's is the
//! user's edit of it; any other row is a material the user added. A row
//! that cannot be read stays in the list with its error, so the user can
//! see it and remove it; it never takes down the others.

use serde::Serialize;

use crate::builtin;
use crate::error::Error;
use crate::material::Material;

/// Where a material in the list comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    /// A built-in material as it ships.
    BuiltIn,
    /// A built-in material the user edited. Removing the edit brings back
    /// the built-in values.
    Edited,
    /// A material the user added.
    Added,
}

/// One material of the list.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub id: String,
    pub origin: Origin,
    /// The material, or why the library's row for it cannot be read.
    pub material: Result<Material, Error>,
}

/// The list: the built-in materials in the order of F-502, each with the
/// user's edit where `rows` has one, then the materials the user added, by
/// name. `rows` pairs each row's id with its TOML. An error means a
/// built-in material is broken, which the tests rule out.
pub fn catalog<'a>(
    rows: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Result<Vec<Entry>, Error> {
    let mut entries: Vec<Entry> = builtin()?
        .into_iter()
        .map(|material| Entry {
            id: material.id.clone(),
            origin: Origin::BuiltIn,
            material: Ok(material),
        })
        .collect();
    let mut added = Vec::new();
    for (id, text) in rows {
        let material = read_row(id, text);
        match entries.iter_mut().find(|e| e.id == id) {
            Some(entry) => {
                entry.origin = Origin::Edited;
                entry.material = material;
            }
            None => added.push(Entry {
                id: id.to_string(),
                origin: Origin::Added,
                material,
            }),
        }
    }
    added.sort_by_cached_key(|e| {
        let name = e.material.as_ref().map_or("", |m| m.name.as_str());
        (name.to_lowercase(), e.id.clone())
    });
    entries.extend(added);
    Ok(entries)
}

/// A library row's material, checked as an edited one, whose id must be
/// the row's.
pub fn read_row(id: &str, text: &str) -> Result<Material, Error> {
    let label = format!("{id} (library)");
    let material = Material::parse_edited(&label, text)?;
    if material.id != id {
        return Err(Error::Material {
            material: label,
            message: format!("the row holds the material {:?}", material.id),
        });
    }
    Ok(material)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::builtin_material;
    use crate::edit::{copied, edited};

    fn pla() -> Material {
        builtin_material("pla").unwrap().unwrap()
    }

    #[test]
    fn without_rows_the_list_is_the_built_in_materials() {
        let list = catalog([]).unwrap();
        let ids: Vec<&str> = list.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, crate::builtin_ids().collect::<Vec<_>>());
        assert!(list.iter().all(|e| e.origin == Origin::BuiltIn));
        assert!(list.iter().all(|e| e.material.is_ok()));
    }

    #[test]
    fn an_edit_takes_the_built_in_materials_place() {
        let mut values = pla().values();
        values.density_g_per_cm3 = 1.3;
        let edit = edited(&pla(), Some(&pla()), values).unwrap();
        let text = edit.to_toml().unwrap();
        let list = catalog([("pla", text.as_str())]).unwrap();
        assert_eq!(list.len(), 7);
        assert_eq!(list[0].id, "pla");
        assert_eq!(list[0].origin, Origin::Edited);
        assert_eq!(list[0].material, Ok(edit));
    }

    #[test]
    fn added_materials_follow_by_name() {
        let zeta = copied(&pla(), "user-a".into(), "zeta PLA").unwrap();
        let alpha = copied(&pla(), "user-b".into(), "Alpha PLA").unwrap();
        let (z, a) = (zeta.to_toml().unwrap(), alpha.to_toml().unwrap());
        let list = catalog([("user-a", z.as_str()), ("user-b", a.as_str())]).unwrap();
        let tail: Vec<(&str, Origin)> = list[7..]
            .iter()
            .map(|e| (e.id.as_str(), e.origin))
            .collect();
        assert_eq!(tail, [("user-b", Origin::Added), ("user-a", Origin::Added)]);
    }

    #[test]
    fn a_row_that_cannot_be_read_stays_with_its_error() {
        let wrong_id = copied(&pla(), "user-other".into(), "Other")
            .unwrap()
            .to_toml()
            .unwrap();
        let list = catalog([
            ("pla", "id = "),
            ("user-broken", "not toml"),
            ("user-moved", wrong_id.as_str()),
        ])
        .unwrap();
        assert_eq!(list[0].origin, Origin::Edited);
        assert!(matches!(list[0].material, Err(Error::MaterialParse { .. })));
        let broken = list.iter().find(|e| e.id == "user-broken").unwrap();
        assert_eq!(broken.origin, Origin::Added);
        assert!(broken.material.is_err());
        let moved = list.iter().find(|e| e.id == "user-moved").unwrap();
        let err = moved.material.as_ref().unwrap_err().to_string();
        assert!(
            err.contains("the row holds the material \"user-other\""),
            "{err}"
        );
        // The others are untouched.
        assert!(list[1..7].iter().all(|e| e.material.is_ok()));
    }

    #[test]
    fn a_row_of_an_added_material_names_its_fit_material() {
        let copy = copied(&pla(), "user-sunlu".into(), "Sunlu PLA").unwrap();
        let text = copy.to_toml().unwrap();
        assert!(text.contains("fit_material = \"pla\""), "{text}");
        assert_eq!(read_row("user-sunlu", &text).unwrap().fit_key(), "pla");
        let without = text.replace("fit_material = \"pla\"\n", "");
        let err = read_row("user-sunlu", &without).unwrap_err().to_string();
        assert!(err.contains("fit_material must name"), "{err}");
    }

    #[test]
    fn a_row_may_hold_values_the_user_entered_but_no_broken_one() {
        let mut m = pla();
        m.density.cite.clear();
        let text = m.to_toml().unwrap();
        assert!(read_row("pla", &text).is_ok());
        m.density.g_per_cm3 = -1.0;
        let text = m.to_toml().unwrap();
        assert!(matches!(
            read_row("pla", &text),
            Err(Error::Material { .. })
        ));
    }
}

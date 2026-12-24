//! The components the user sees (F-400): the built-in ones, each with the
//! user's edit where there is one, and the ones the user added.
//!
//! As for materials ([`crate::catalog`]), a library row whose id is a
//! built-in component's is the user's edit of it, and any other row is one
//! the user added. A row that cannot be read stays in the list with its
//! error and never takes down the others.

use super::{Component, builtin};
use crate::catalog::Origin;
use crate::error::Error;

/// One component of the list.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub id: String,
    pub origin: Origin,
    /// The component, or why the library's row for it cannot be read.
    pub component: Result<Component, Error>,
}

/// The list: the built-in components, each with the user's edit where
/// `rows` has one, then the ones the user added, by name. `rows` pairs
/// each row's id with its TOML. An error means a built-in component is
/// broken, which the tests rule out.
pub fn catalog<'a>(
    rows: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Result<Vec<Entry>, Error> {
    let mut entries: Vec<Entry> = builtin()?
        .into_iter()
        .map(|component| Entry {
            id: component.id.clone(),
            origin: Origin::BuiltIn,
            component: Ok(component),
        })
        .collect();
    let mut added = Vec::new();
    for (id, text) in rows {
        let component = read_row(id, text);
        match entries.iter_mut().find(|e| e.id == id) {
            Some(entry) => {
                entry.origin = Origin::Edited;
                entry.component = component;
            }
            None => added.push(Entry {
                id: id.to_string(),
                origin: Origin::Added,
                component,
            }),
        }
    }
    added.sort_by_cached_key(|e| {
        let title = e
            .component
            .as_ref()
            .map_or_else(|_| String::new(), Component::title);
        (title.to_lowercase(), e.id.clone())
    });
    entries.extend(added);
    Ok(entries)
}

/// A library row's component, whose id must be the row's.
pub fn read_row(id: &str, text: &str) -> Result<Component, Error> {
    let label = format!("{id} (library)");
    let component = Component::parse_edited(&label, text)?;
    if component.id != id {
        return Err(Error::Component {
            component: label,
            message: format!("the row holds the component {:?}", component.id),
        });
    }
    Ok(component)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::component::edit::edited;

    fn toml(id: &str, model: &str) -> String {
        let source = builtin().unwrap().remove(0);
        let mut draft = source.draft();
        draft.maker = String::new();
        draft.model = model.into();
        edited(id.into(), None, None, draft)
            .unwrap()
            .to_toml()
            .unwrap()
    }

    #[test]
    fn without_rows_the_list_is_the_built_in_components() {
        let list = catalog([]).unwrap();
        assert_eq!(list.len(), builtin().unwrap().len());
        assert!(list.iter().all(|e| e.origin == Origin::BuiltIn));
        assert!(list.iter().all(|e| e.component.is_ok()));
    }

    #[test]
    fn an_edit_takes_the_built_in_ones_place_and_the_users_follow_by_name() {
        let id = "mabuchi-rs-540sh";
        let (edit, z, a) = (
            toml(id, "Mine"),
            toml("user-z", "zeta"),
            toml("user-a", "Alpha"),
        );
        let list = catalog([
            (id, edit.as_str()),
            ("user-z", z.as_str()),
            ("user-a", a.as_str()),
        ])
        .unwrap();
        let at = list.iter().position(|e| e.id == id).unwrap();
        assert!(at < builtin().unwrap().len());
        assert_eq!(list[at].origin, Origin::Edited);
        assert_eq!(list[at].component.as_ref().unwrap().model, "Mine");
        let tail: Vec<&str> = list[list.len() - 2..]
            .iter()
            .map(|e| e.id.as_str())
            .collect();
        assert_eq!(tail, ["user-a", "user-z"]);
    }

    #[test]
    fn a_row_that_cannot_be_read_stays_with_its_error() {
        let moved = toml("user-other", "Other");
        let list = catalog([("user-broken", "not toml"), ("user-moved", moved.as_str())]).unwrap();
        let find = |id: &str| list.iter().find(|e| e.id == id).unwrap();
        assert!(matches!(
            find("user-broken").component,
            Err(Error::ComponentParse { .. })
        ));
        let err = find("user-moved")
            .component
            .as_ref()
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("the row holds the component \"user-other\""),
            "{err}"
        );
        assert!(list[..list.len() - 2].iter().all(|e| e.component.is_ok()));
    }
}

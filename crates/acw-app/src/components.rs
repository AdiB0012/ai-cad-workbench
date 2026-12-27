//! The component library as the window shows it (F-400, F-402): the
//! built-in components, the user's edits of them and the ones the user
//! added.
//!
//! The library database (`acw-store`) keeps the user's components, and the
//! rules engine (`acw-rules`) checks a spec and decides which of its
//! values still cite a source. The window sends a whole spec without its
//! sources and gets the list back as the components slice.

use std::sync::OnceLock;

use acw_rules::Origin;
use acw_rules::component::catalog::{Entry, catalog};
use acw_rules::component::edit::{Draft, edited, new_id};
use acw_rules::component::reading::{self, Filled};
use acw_rules::component::{Component, Unmeasured, builtin_component};
use acw_store::{ComponentRow, Library};
use serde::Serialize;

use crate::workbench::Failure;

/// The components slice.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ComponentsView {
    /// The built-in components, then the user's, by name.
    pub components: Vec<ComponentView>,
    /// Whether the library's rows are in the list, so a change can be
    /// kept.
    pub editable: bool,
    /// Why they are not. The built-in components show all the same.
    pub error: Option<Failure>,
}

impl Default for ComponentsView {
    /// The built-in components before the library opens: what a new
    /// workbench shows. They are read once.
    fn default() -> Self {
        static BUILT_IN: OnceLock<ComponentsView> = OnceLock::new();
        BUILT_IN.get_or_init(|| Components::new().view()).clone()
    }
}

/// One component.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ComponentView {
    pub id: String,
    pub origin: Origin,
    /// The spec, with the sources its values cite; `None` when the
    /// library's row cannot be read.
    pub spec: Option<Component>,
    /// The sizes nobody has measured on the real component, which the
    /// window names wherever it shows the component.
    pub unmeasured: Vec<Unmeasured>,
    /// Why the library's row cannot be read.
    pub error: Option<String>,
}

/// The components, as the built-in data and the library's rows last gave
/// them. The library itself belongs to [`crate::materials::Materials`], so
/// the app holds one connection to it.
#[derive(Debug)]
pub struct Components {
    entries: Vec<Entry>,
    /// Whether the library's rows are in the list.
    loaded: bool,
    /// Why they are not.
    error: Option<Failure>,
}

/// What a new component was filled in from (F-403).
#[derive(Debug)]
pub struct FromFiles<'f> {
    pub filled: &'f Filled,
    /// Where the files can be had, or empty.
    pub url: &'f str,
    /// The day they were read, as `2026-12-27`.
    pub day: &'f str,
}

impl Default for Components {
    fn default() -> Self {
        Self::new()
    }
}

impl Components {
    /// The built-in components alone, until the library is open.
    pub fn new() -> Self {
        let mut components = Self {
            entries: Vec::new(),
            loaded: false,
            error: None,
        };
        components.take(&[]);
        components
    }

    /// Reads the list again from the library, or notes why it is not open.
    pub fn load(&mut self, library: Result<&Library, &str>) {
        let rows = match library {
            Ok(library) => library.components().map_err(Failure::from),
            Err(why) => Err(Failure::new(
                "library",
                format!("your components cannot be read: {why}"),
            )),
        };
        self.loaded = rows.is_ok();
        self.error = rows.as_ref().err().cloned();
        self.take(&rows.unwrap_or_default());
    }

    fn take(&mut self, rows: &[ComponentRow]) {
        match catalog(rows.iter().map(|r| (r.id.as_str(), r.toml.as_str()))) {
            Ok(entries) => self.entries = entries,
            Err(err) => {
                // A built-in component that does not read is a broken
                // build, which the tests rule out.
                self.entries = Vec::new();
                self.loaded = false;
                self.error = Some(invalid(err));
            }
        }
    }

    /// The components that can be read, for the assistant's tools and the
    /// forms (F-404).
    pub fn readable(&self) -> Vec<Component> {
        self.entries
            .iter()
            .filter_map(|entry| entry.component.as_ref().ok().cloned())
            .collect()
    }

    /// The slice.
    pub fn view(&self) -> ComponentsView {
        ComponentsView {
            components: self
                .entries
                .iter()
                .map(|e| {
                    let spec = e.component.as_ref().ok();
                    ComponentView {
                        id: e.id.clone(),
                        origin: e.origin,
                        unmeasured: spec.map(Component::unmeasured).unwrap_or_default(),
                        spec: spec.cloned(),
                        error: e.component.as_ref().err().map(ToString::to_string),
                    }
                })
                .collect(),
            editable: self.loaded,
            error: self.error.clone(),
        }
    }

    /// Saves the user's `draft` for the component `id`, or as a new
    /// component without one, and answers its id. An edit that gives a
    /// built-in component back its own values removes the edit. A new one
    /// names the files it was filled in `from` as the source of what they
    /// said (F-403).
    pub fn save(
        &mut self,
        library: &Library,
        id: Option<&str>,
        draft: Draft,
        from: Option<&FromFiles<'_>>,
    ) -> Result<String, Failure> {
        self.ready_to_write(library)?;
        let component = match id {
            Some(id) => {
                let entry = self.entry(id)?;
                let builtin = builtin_component(id).map_err(invalid)?;
                let current = entry.component.as_ref().ok();
                edited(id.to_string(), current, builtin.as_ref(), draft).map_err(invalid)?
            }
            None => {
                let id = new_id(&draft.title(), |id| self.entries.iter().any(|e| e.id == id));
                let mut component = edited(id, None, None, draft).map_err(invalid)?;
                if let Some(FromFiles { filled, url, day }) = from {
                    reading::cite(&mut component, filled, url, day);
                    component.validate_edited().map_err(invalid)?;
                }
                component
            }
        };
        if builtin_component(&component.id).map_err(invalid)?.as_ref() == Some(&component) {
            library.remove_component(&component.id)?;
        } else {
            library.save_component(&ComponentRow {
                id: component.id.clone(),
                toml: component.to_toml().map_err(invalid)?,
            })?;
        }
        self.load(Ok(library));
        Ok(component.id)
    }

    /// Removes the user's component `id`: the edit of a built-in one,
    /// which then has its built-in values again, or one the user added.
    /// A project that holds it keeps its own copy.
    pub fn remove(&mut self, library: &Library, id: &str) -> Result<(), Failure> {
        self.ready_to_write(library)?;
        if self.entry(id)?.origin == Origin::BuiltIn {
            return Err(Failure::new(
                "component_builtin",
                format!("{id} is a built-in component without an edit"),
            ));
        }
        library.remove_component(id)?;
        self.load(Ok(library));
        Ok(())
    }

    fn entry(&self, id: &str) -> Result<&Entry, Failure> {
        self.entries.iter().find(|e| e.id == id).ok_or_else(|| {
            Failure::new(
                "component_unknown",
                format!("no component has the id {id:?}"),
            )
        })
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

/// The library database cannot keep a component.
pub fn unavailable(why: &str) -> Failure {
    Failure::new(
        "library_unavailable",
        format!("the library database cannot keep components: {why}"),
    )
}

fn invalid(err: acw_rules::Error) -> Failure {
    Failure::new("component_invalid", err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SERVO: &str = "hitec-hs-422";

    fn open() -> (Components, Library) {
        let library = Library::in_memory().unwrap();
        let mut components = Components::new();
        components.load(Ok(&library));
        (components, library)
    }

    fn draft(components: &Components, id: &str) -> Draft {
        let entry = components.entry(id).unwrap();
        entry.component.as_ref().unwrap().draft()
    }

    #[test]
    fn a_measured_built_in_component_is_an_edit_and_can_be_restored() {
        let (mut components, library) = open();
        let mut servo = draft(&components, SERVO);
        servo.envelope.measured = true;
        let id = components.save(&library, Some(SERVO), servo, None).unwrap();
        assert_eq!(id, SERVO);
        let entry = components.entry(SERVO).unwrap();
        assert_eq!(entry.origin, Origin::Edited);
        assert!(entry.component.as_ref().unwrap().envelope.measured);
        assert_eq!(library.components().unwrap().len(), 1);

        // Its own values again: the row goes.
        let mut servo = draft(&components, SERVO);
        servo.envelope.measured = false;
        components.save(&library, Some(SERVO), servo, None).unwrap();
        assert_eq!(components.entry(SERVO).unwrap().origin, Origin::BuiltIn);
        assert!(library.components().unwrap().is_empty());
        let err = components.remove(&library, SERVO).unwrap_err();
        assert_eq!(err.code, "component_builtin");
    }

    #[test]
    fn a_new_component_gets_an_id_of_its_own() {
        let (mut components, library) = open();
        let mut servo = draft(&components, SERVO);
        servo.maker = String::new();
        servo.model = "My servo".into();
        let first = components
            .save(&library, None, servo.clone(), None)
            .unwrap();
        let second = components.save(&library, None, servo, None).unwrap();
        assert_eq!(
            (first.as_str(), second.as_str()),
            ("user-my-servo", "user-my-servo-2")
        );
        let view = components.view();
        let added = view.components.iter().find(|c| c.id == first).unwrap();
        assert_eq!(added.origin, Origin::Added);
        assert!(added.spec.as_ref().unwrap().sources.is_empty());
        components.remove(&library, &first).unwrap();
        assert_eq!(
            components.entry(&first).unwrap_err().code,
            "component_unknown"
        );
    }

    #[test]
    fn nothing_is_saved_while_the_library_is_closed_or_the_draft_is_wrong() {
        let mut closed = Components::new();
        closed.load(Err("no folder"));
        let view = closed.view();
        assert!(!view.editable);
        assert!(view.error.unwrap().detail.contains("no folder"));
        assert!(!view.components.is_empty(), "the built-in ones show");

        let (mut components, library) = open();
        let mut servo = draft(&components, SERVO);
        servo.model = " ".into();
        let err = components
            .save(&library, Some(SERVO), servo, None)
            .unwrap_err();
        assert_eq!(err.code, "component_invalid");
        assert!(err.detail.contains("model must not be empty"), "{err:?}");
        assert!(library.components().unwrap().is_empty());
    }

    /// A row that cannot be read shows with its reason, and saving a whole
    /// spec over it mends it.
    #[test]
    fn a_broken_row_can_be_filled_in_again_or_removed() {
        let (mut components, library) = open();
        for id in ["user-a", "user-b"] {
            let row = ComponentRow {
                id: id.into(),
                toml: "not toml".into(),
            };
            library.save_component(&row).unwrap();
        }
        components.load(Ok(&library));
        let view = components.view();
        let broken = view.components.iter().find(|c| c.id == "user-a").unwrap();
        assert!(broken.spec.is_none());
        assert!(broken.error.as_ref().unwrap().contains("does not parse"));
        let mut servo = draft(&components, SERVO);
        servo.model = "Mended".into();
        components
            .save(&library, Some("user-a"), servo, None)
            .unwrap();
        assert!(components.entry("user-a").unwrap().component.is_ok());
        components.remove(&library, "user-b").unwrap();
        assert_eq!(library.components().unwrap().len(), 1);
    }
}

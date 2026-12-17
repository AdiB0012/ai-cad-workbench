//! The project state the core holds in memory, and the change sets that
//! change it (architecture, "Data and storage", "Layers").
//!
//! A [`ChangeSet`] says what each touched item becomes: a parameter's
//! expression, a part's feature graph, an intent record, or nothing when
//! it goes away. Applying one returns its exact inverse, so undo restores
//! the state before it, item by item (F-105).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::Error;
use crate::params::ParameterSet;

/// Who wrote an intent record (D-09).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Author {
    User,
    Ai,
}

/// Why a feature exists or a decision was taken (F-207, D-09).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Intent {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feature: Option<String>,
    pub text: String,
    pub author: Author,
    /// When it was written, as RFC 3339. The caller stamps it; nothing in a
    /// rebuild reads it (NF-09).
    pub at: String,
}

/// What a set of edits makes of each item it touches. `None` removes the
/// item. Maps keep their keys sorted, so the same edits always give the
/// same change set and the same journal entry (NF-09).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ChangeSet {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub parameters: BTreeMap<String, Option<String>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub parts: BTreeMap<String, Option<Value>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub intents: BTreeMap<String, Option<Intent>>,
}

impl ChangeSet {
    pub fn is_empty(&self) -> bool {
        self.parameters.is_empty() && self.parts.is_empty() && self.intents.is_empty()
    }

    pub fn set_parameter(mut self, name: &str, expression: &str) -> Self {
        self.parameters
            .insert(name.to_string(), Some(expression.to_string()));
        self
    }

    pub fn remove_parameter(mut self, name: &str) -> Self {
        self.parameters.insert(name.to_string(), None);
        self
    }

    pub fn set_part(mut self, id: &str, graph: Value) -> Self {
        self.parts.insert(id.to_string(), Some(graph));
        self
    }

    pub fn remove_part(mut self, id: &str) -> Self {
        self.parts.insert(id.to_string(), None);
        self
    }

    pub fn add_intent(mut self, id: &str, intent: Intent) -> Self {
        self.intents.insert(id.to_string(), Some(intent));
        self
    }

    /// `later` applied after `self`, as one change set: for each item, the
    /// last word wins.
    pub fn then(mut self, later: &ChangeSet) -> Self {
        for (k, v) in &later.parameters {
            self.parameters.insert(k.clone(), v.clone());
        }
        for (k, v) in &later.parts {
            self.parts.insert(k.clone(), v.clone());
        }
        for (k, v) in &later.intents {
            self.intents.insert(k.clone(), v.clone());
        }
        self
    }
}

/// The project as the core holds it: one copy, changed only through
/// transactions.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ProjectState {
    params: ParameterSet,
    parts: BTreeMap<String, Value>,
    intents: BTreeMap<String, Intent>,
}

impl ProjectState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn params(&self) -> &ParameterSet {
        &self.params
    }

    pub fn part(&self, id: &str) -> Option<&Value> {
        self.parts.get(id)
    }

    pub fn part_ids(&self) -> impl Iterator<Item = &str> {
        self.parts.keys().map(String::as_str)
    }

    pub fn intent(&self, id: &str) -> Option<&Intent> {
        self.intents.get(id)
    }

    pub fn intents(&self) -> impl Iterator<Item = (&str, &Intent)> {
        self.intents.iter().map(|(k, v)| (k.as_str(), v))
    }

    /// Apply a change set and return its inverse. Items already as the
    /// change set says are left out of the inverse, so a change that
    /// changes nothing has an empty inverse. Nothing is applied when an
    /// item is refused, such as a parameter whose expression does not
    /// parse.
    pub fn apply(&mut self, change: &ChangeSet) -> Result<ChangeSet, Error> {
        // Check everything first, so a refusal leaves the state untouched.
        let mut params = self.params.clone();
        let mut inverse = ChangeSet::default();
        for (name, source) in &change.parameters {
            let before = params.source(name).map(str::to_string);
            if before.as_deref() == source.as_deref() {
                continue;
            }
            match source {
                Some(source) => params.set(name, source)?,
                None => {
                    params.remove(name);
                }
            }
            inverse.parameters.insert(name.clone(), before);
        }
        for (id, graph) in &change.parts {
            // A feature graph is an object (Appendix B). Null would read
            // back from the journal as "remove" (NF-08).
            if let Some(graph) = graph
                && !graph.is_object()
            {
                return Err(Error::BadPart {
                    id: id.clone(),
                    reason: "a part's feature graph is a JSON object",
                });
            }
            let before = self.parts.get(id).cloned();
            if before.as_ref() != graph.as_ref() {
                inverse.parts.insert(id.clone(), before);
            }
        }
        for (id, intent) in &change.intents {
            let before = self.intents.get(id).cloned();
            if before.as_ref() != intent.as_ref() {
                inverse.intents.insert(id.clone(), before);
            }
        }
        self.params = params;
        for (id, graph) in &change.parts {
            match graph {
                Some(graph) => self.parts.insert(id.clone(), graph.clone()),
                None => self.parts.remove(id),
            };
        }
        for (id, intent) in &change.intents {
            match intent {
                Some(intent) => self.intents.insert(id.clone(), intent.clone()),
                None => self.intents.remove(id),
            };
        }
        Ok(inverse)
    }

    /// The change set that turns `self` into `after`, item by item: what a
    /// workspace's edits come to, once they are done.
    pub fn diff(&self, after: &ProjectState) -> ChangeSet {
        let mut change = ChangeSet::default();
        let names: std::collections::BTreeSet<&str> =
            self.params.names().chain(after.params.names()).collect();
        for name in names {
            let (a, b) = (self.params.source(name), after.params.source(name));
            if a != b {
                change
                    .parameters
                    .insert(name.to_string(), b.map(str::to_string));
            }
        }
        diff_maps(&self.parts, &after.parts, &mut change.parts);
        diff_maps(&self.intents, &after.intents, &mut change.intents);
        change
    }
}

fn diff_maps<T: Clone + PartialEq>(
    before: &BTreeMap<String, T>,
    after: &BTreeMap<String, T>,
    out: &mut BTreeMap<String, Option<T>>,
) {
    for (k, b) in after {
        if before.get(k) != Some(b) {
            out.insert(k.clone(), Some(b.clone()));
        }
    }
    for k in before.keys() {
        if !after.contains_key(k) {
            out.insert(k.clone(), None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn intent(text: &str) -> Intent {
        Intent {
            part: Some("chassis".into()),
            feature: Some("floor".into()),
            text: text.into(),
            author: Author::Ai,
            at: "2026-12-17T10:00:00Z".into(),
        }
    }

    #[test]
    fn apply_returns_the_exact_inverse() {
        let mut state = ProjectState::new();
        state
            .apply(&ChangeSet::default().set_parameter("base_t", "4 mm"))
            .unwrap();
        let before = state.clone();
        let change = ChangeSet::default()
            .set_parameter("base_t", "7 mm")
            .set_parameter("axis_h", "base_t + 25 mm")
            .set_part("chassis", json!({"features": []}))
            .add_intent("i1", intent("Thicker base for the motor"));
        let inverse = state.apply(&change).unwrap();
        assert_eq!(inverse.parameters["base_t"].as_deref(), Some("4 mm"));
        assert_eq!(inverse.parameters["axis_h"], None);
        assert_eq!(inverse.parts["chassis"], None);
        state.apply(&inverse).unwrap();
        assert_eq!(state, before);
    }

    #[test]
    fn a_refused_item_leaves_the_state_untouched() {
        let mut state = ProjectState::new();
        let before = state.clone();
        let change = ChangeSet::default()
            .set_part("chassis", json!({}))
            .set_parameter("bad", "3 +");
        assert!(matches!(state.apply(&change), Err(Error::Parse { .. })));
        assert_eq!(state, before);
    }

    #[test]
    fn a_change_that_changes_nothing_has_an_empty_inverse() {
        let mut state = ProjectState::new();
        let change = ChangeSet::default().set_parameter("a", "1 mm");
        state.apply(&change).unwrap();
        assert!(state.apply(&change).unwrap().is_empty());
        assert!(
            state
                .apply(&ChangeSet::default().remove_part("x"))
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn diff_is_what_apply_needs() {
        let mut a = ProjectState::new();
        a.apply(
            &ChangeSet::default()
                .set_parameter("x", "1 mm")
                .set_part("p", json!({"v": 1}))
                .add_intent("i", intent("one")),
        )
        .unwrap();
        let mut b = a.clone();
        b.apply(
            &ChangeSet::default()
                .remove_parameter("x")
                .set_parameter("y", "2 mm")
                .set_part("p", json!({"v": 2}))
                .set_part("q", json!({"v": 3})),
        )
        .unwrap();
        let change = a.diff(&b);
        let mut c = a.clone();
        c.apply(&change).unwrap();
        assert_eq!(c, b);
        assert!(b.diff(&c).is_empty());
    }

    #[test]
    fn a_part_graph_is_an_object_so_the_journal_reads_it_back() {
        let mut state = ProjectState::new();
        for bad in [json!(null), json!(3), json!("graph"), json!([])] {
            let err = state
                .apply(&ChangeSet::default().set_part("p", bad))
                .unwrap_err();
            assert!(matches!(err, Error::BadPart { .. }), "{err:?}");
        }
        // A change set reads back from JSON as it was: Some(graph) stays a
        // graph, None stays a removal.
        let change = ChangeSet::default()
            .set_part("p", json!({"features": []}))
            .remove_part("q")
            .set_parameter("a", "1 mm")
            .remove_parameter("b")
            .add_intent("i", intent("why"));
        let text = serde_json::to_string(&change).unwrap();
        let back: ChangeSet = serde_json::from_str(&text).unwrap();
        assert_eq!(back, change);
    }

    #[test]
    fn change_sets_compose_with_the_last_word_winning() {
        let first = ChangeSet::default()
            .set_parameter("a", "1 mm")
            .set_parameter("b", "2 mm");
        let second = ChangeSet::default()
            .remove_parameter("a")
            .set_parameter("c", "3 mm");
        let both = first.then(&second);
        assert_eq!(both.parameters["a"], None);
        assert_eq!(both.parameters["b"].as_deref(), Some("2 mm"));
        assert_eq!(both.parameters["c"].as_deref(), Some("3 mm"));
    }
}

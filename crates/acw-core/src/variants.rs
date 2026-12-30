//! The variants of a project, and what a kept version holds of it (F-114;
//! architecture, "Versions and variants").
//!
//! A kept version is the **design**: everything the project's parts are
//! built, placed, printed and exported from. What the user did, wants and
//! knows is not part of it: the print records, the project plan, the
//! decisions and the prices belong to the project, whichever design is
//! open. So going back to a version never takes a print record away.
//!
//! [`Variants`] is what `variants.json` holds. One design is open at a time:
//! a variant, or the original the project began with, which needs no entry.
//! The project's own files hold the open one. Each of the others names the
//! kept version it is in, so changing over loses nothing.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::display;
use crate::error::Error;
use crate::names::is_identifier;
use crate::state::{ChangeSet, ProjectState};

/// The schema version of `variants.json` this module reads and writes.
pub const SCHEMA_VERSION: u32 = 1;

/// The most variants of a project.
pub const MAX_VARIANTS: usize = 100;

/// The project's variants.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Variants {
    /// The variant that is open. None while the original is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open: Option<String>,
    /// The version the original is in, while a variant is open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub variants: BTreeMap<String, Variant>,
}

/// Another idea for the same project, beside the original.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Variant {
    /// What the user calls it.
    pub name: String,
    /// The version it started from, by its id. That one may be gone.
    pub from: String,
    /// The version it is in, while it is not the open one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holds: Option<String>,
}

/// Whether `id` can name a kept version: the time it was kept, with `-` for
/// every `:`, and a number when that second has more than one. A version's
/// file is named after it, so nothing else gets through.
pub fn is_version_id(id: &str) -> bool {
    id.len() <= 40
        && id.starts_with(|c: char| c.is_ascii_digit())
        && id
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '-' | 'T' | 'Z'))
}

impl Variants {
    pub fn is_empty(&self) -> bool {
        self.open.is_none() && self.variants.is_empty()
    }

    /// Why these cannot be a project's variants, if they cannot.
    pub fn problem(&self) -> Option<String> {
        if self.variants.len() > MAX_VARIANTS {
            return Some(format!("a project has at most {MAX_VARIANTS} variants"));
        }
        if let Some(open) = &self.open
            && !self.variants.contains_key(open)
        {
            return Some(format!("the open variant {open:?} is not there"));
        }
        if let Some(reason) = held(self.original.as_deref(), self.open.is_none()) {
            return Some(format!("the original {reason}"));
        }
        for (id, variant) in &self.variants {
            if !is_identifier(id) {
                return Some(format!(
                    "{id:?} is not a variant's id: a lower-case letter, then a-z, 0-9 or _"
                ));
            }
            if let Some(reason) = name_problem(&variant.name) {
                return Some(format!("variant {id:?}: {reason}"));
            }
            if self.named(&variant.name, Some(id)).is_some() {
                return Some(format!("two variants are called {:?}", variant.name));
            }
            if !is_version_id(&variant.from) {
                return Some(format!("variant {id:?} is from no version's id"));
            }
            let open = self.open.as_ref() == Some(id);
            if let Some(reason) = held(variant.holds.as_deref(), open) {
                return Some(format!("variant {id:?} {reason}"));
            }
        }
        None
    }

    /// The version that holds a design which is not open: a variant's, or
    /// the original's for None. None when that one is open or unknown.
    pub fn held(&self, variant: Option<&str>) -> Option<&str> {
        match variant {
            Some(id) => self.variants.get(id)?.holds.as_deref(),
            None => self.original.as_deref(),
        }
    }

    /// Every version one of the designs that are not open is in.
    pub fn holding(&self) -> impl Iterator<Item = &str> {
        self.original
            .as_deref()
            .into_iter()
            .chain(self.variants.values().filter_map(|v| v.holds.as_deref()))
    }

    /// These with `to` open, and the one that was open in the version
    /// `kept`. Unchanged when `to` is not there.
    #[must_use]
    pub fn opened(mut self, to: Option<&str>, kept: &str) -> Self {
        if to.is_some_and(|id| !self.variants.contains_key(id)) || to == self.open.as_deref() {
            return self;
        }
        for (id, place) in [(self.open.take(), Some(kept)), (to.map(String::from), None)] {
            let place = place.map(String::from);
            match &id {
                None => self.original = place,
                Some(id) => {
                    if let Some(variant) = self.variants.get_mut(id) {
                        variant.holds = place;
                    }
                }
            }
        }
        self.open = to.map(String::from);
        self
    }

    /// The variant called `name`, however its letters are written, other
    /// than `but`.
    pub fn named(&self, name: &str, but: Option<&str>) -> Option<&str> {
        let name = display::folded(name);
        self.variants
            .iter()
            .find(|(id, other)| but != Some(id) && display::folded(&other.name) == name)
            .map(|(id, _)| id.as_str())
    }
}

/// What is wrong with the version a design names as the one it is in: the
/// open one has none, every other one has one.
fn held(version: Option<&str>, open: bool) -> Option<&'static str> {
    match version {
        Some(_) if open => Some("is open and in a version at once"),
        None if !open => Some("is not open and in no version"),
        Some(id) if !is_version_id(id) => Some("is in no version's id"),
        _ => None,
    }
}

/// Why `name` cannot be what a version or a variant is called: it is a name
/// as [`display::tidy`] keeps one.
pub fn name_problem(name: &str) -> Option<String> {
    match display::tidy(name) {
        Ok(tidy) if tidy == name => None,
        Ok(_) => Some("a name has single spaces between its words".into()),
        Err(reason) => Some(reason),
    }
}

impl ProjectState {
    /// The design as it is, as a change to a project without anything: what
    /// a kept version holds. A kind of item that is added to the state
    /// later is in it, unless this says that it is none of the design.
    pub fn design(&self) -> ChangeSet {
        let mut design = self.clone();
        design.take_records_of(&Self::new());
        Self::new().diff(&design)
    }

    /// This project with the design a version kept, and its own records.
    ///
    /// What is known of a file that both have stays as it is now: whether it
    /// may be passed on is a fact about the file and not about the design
    /// (F-709).
    pub fn with_design(&self, design: &ChangeSet) -> Result<Self, Error> {
        let mut after = Self::new();
        after.apply(design)?;
        after.take_records_of(self);
        let known: Vec<(String, _)> = after
            .references()
            .filter_map(|(file, _)| Some((file.to_string(), self.reference(file)?.clone())))
            .collect();
        let known = known
            .into_iter()
            .fold(ChangeSet::default(), |change, (file, record)| {
                change.set_reference(&file, record)
            });
        after.apply(&known)?;
        Ok(after)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use serde_json::json;

    use super::*;

    const V1: &str = "2026-12-27T17-20-11Z";
    const V2: &str = "2026-12-27T17-20-11Z-2";

    fn two() -> Variants {
        serde_json::from_value(json!({
            "open": "long",
            "original": V1,
            "variants": {
                "long": { "name": "Long nose", "from": V1 },
                "short": { "name": "Short nose", "from": V1, "holds": V2 },
            },
        }))
        .unwrap()
    }

    /// A project with something in every field, records and design. Taken
    /// apart field by field, so a new field of the change set stops the
    /// build here until someone says which of the two it is.
    #[test]
    fn a_design_is_everything_but_the_projects_records() {
        let change: ChangeSet = serde_json::from_value(json!({
            "parameters": { "wall": "2 mm" },
            "parts": { "nose": { "features": [] } },
            "targets": { "p1s": {} },
            "default_target": "p1s",
            "components": { "m3": {} },
            "skeleton": { "mid": { "kind": "plane", "plane": "XY" } },
            "clearance_mm": 0.3,
            "scale": 0.5,
            "export_resolution": "coarse",
            "plates": [{ "number": 1, "pieces": [
                { "part": "nose", "copy": 1, "x_mm": 9.0, "y_mm": 9.0 },
            ] }],
            "prices": { "currency": "EUR" },
            "variants": two(),
            "layout": { "id": "rc_car", "name": "RC car" },
        }))
        .unwrap();
        let mut state = ProjectState::new();
        state.apply(&change).unwrap();
        let ChangeSet {
            parameters,
            parts,
            intents: _,
            targets,
            default_target,
            components,
            prints,
            skeleton,
            interfaces: _,
            joints: _,
            cables: _,
            placements: _,
            clearance_mm,
            plan,
            scale,
            export_resolution,
            references: _,
            blueprints: _,
            decisions,
            prices,
            plates,
            variants,
            layout,
        } = state.design();
        assert_eq!(parameters.len(), 1);
        assert_eq!(parts.len(), 1);
        assert_eq!(targets.len(), 1);
        assert_eq!(default_target, Some(Some("p1s".into())));
        assert_eq!(components.len(), 1);
        assert_eq!(skeleton.len(), 1);
        assert_eq!(clearance_mm, Some(Some(0.3)));
        assert_eq!(scale, Some(0.5));
        assert!(export_resolution.is_some());
        assert!(plates.is_some());
        assert_eq!(layout.map(|layout| layout.id), Some("rc_car".into()));
        assert!(prints.is_empty());
        assert_eq!(
            (plan, decisions, prices, variants),
            (None, None, None, None)
        );
    }

    #[test]
    fn a_version_brings_its_design_and_leaves_the_records() {
        let mut state = ProjectState::new();
        let set = |state: &mut ProjectState, change: ChangeSet| state.apply(&change).unwrap();
        set(
            &mut state,
            ChangeSet::default()
                .set_parameter("wall", "2 mm")
                .set_part("nose", json!({ "features": [1] })),
        );
        let kept = state.design();
        set(
            &mut state,
            ChangeSet::default()
                .set_parameter("wall", "3 mm")
                .set_parameter("tip", "9 mm")
                .set_part("wing", json!({ "features": [] }))
                .set_variants(two()),
        );
        let before = state.clone();
        let after = state.with_design(&kept).unwrap();
        assert_eq!(after.design(), kept);
        assert_eq!(after.variants(), &two());
        assert_eq!(after.part_ids().collect::<Vec<_>>(), ["nose"]);
        // It is one change with its exact inverse, so undo takes it back.
        let change = state.diff(&after);
        let inverse = state.apply(&change).unwrap();
        assert_eq!(state, after);
        state.apply(&inverse).unwrap();
        assert_eq!(state, before);
    }

    #[test]
    fn what_is_known_of_a_file_stays_as_it_is_now() {
        let file = format!("{}.step", "ab".repeat(32));
        let record = |may_share: bool| {
            serde_json::from_value::<crate::ReferenceFile>(json!({
                "name": "motor.step", "bytes": 5, "may_share": may_share,
            }))
            .unwrap()
        };
        let mut state = ProjectState::new();
        state
            .apply(&ChangeSet::default().set_reference(&file, record(true)))
            .unwrap();
        let kept = state.design();
        state
            .apply(&ChangeSet::default().set_reference(&file, record(false)))
            .unwrap();
        let after = state.with_design(&kept).unwrap();
        assert!(!after.reference(&file).unwrap().may_share);
        // A project that no longer knows the file gets it from the version.
        let after = ProjectState::new().with_design(&kept).unwrap();
        assert!(after.reference(&file).unwrap().may_share);
    }

    #[test]
    fn changing_over_says_where_the_one_left_is() {
        let there = two().opened(Some("short"), V2);
        assert_eq!(there.problem(), None);
        assert_eq!(there.open.as_deref(), Some("short"));
        assert_eq!(there.held(Some("long")), Some(V2));
        assert_eq!(there.held(Some("short")), None);
        assert_eq!(there.held(None), Some(V1));
        let back = there.opened(None, V1);
        assert_eq!(back.problem(), None);
        assert_eq!((back.open.as_deref(), back.held(None)), (None, None));
        assert_eq!(
            back.holding().collect::<BTreeSet<_>>(),
            BTreeSet::from([V1, V2])
        );
        // One that is not there, or open already, changes nothing.
        assert_eq!(two().opened(Some("wide"), V2), two());
        assert_eq!(two().opened(Some("long"), V2), two());
    }

    #[test]
    fn variants_that_make_no_sense_are_refused() {
        assert_eq!(two().problem(), None);
        assert_eq!(Variants::default().problem(), None);
        let bad = |change: fn(&mut Variants)| {
            let mut variants = two();
            change(&mut variants);
            let mut state = ProjectState::new();
            let err = state.apply(&ChangeSet::default().set_variants(variants));
            assert!(matches!(err, Err(Error::BadVariants { .. })), "{err:?}");
            assert_eq!(state, ProjectState::new());
        };
        bad(|v| v.open = Some("wide".into()));
        bad(|v| v.open = None);
        bad(|v| v.original = None);
        bad(|v| v.original = Some("../../secret".into()));
        bad(|v| v.variants.get_mut("short").unwrap().holds = None);
        bad(|v| v.variants.get_mut("long").unwrap().holds = Some(V1.into()));
        bad(|v| v.variants.get_mut("short").unwrap().from = "later".into());
        bad(|v| v.variants.get_mut("short").unwrap().name = "LONG NOSE".into());
        bad(|v| v.variants.get_mut("short").unwrap().name = " ".into());
        bad(|v| {
            let one = v.variants.remove("short").unwrap();
            v.variants.insert("Short nose".into(), one);
        });
    }

    #[test]
    fn a_name_is_one_short_line() {
        assert_eq!(name_problem("Nose, 2nd try (für Anna)"), None);
        assert_eq!(name_problem(&"ä".repeat(display::MAX_NAME_CHARS)), None);
        for name in [
            "",
            "  ",
            " a",
            "a ",
            "a  b",
            "a\nb",
            "a\u{202E}b",
            &"a".repeat(61),
        ] {
            assert!(name_problem(name).is_some(), "{name:?}");
        }
    }

    #[test]
    fn a_versions_id_can_name_no_other_file() {
        assert!(is_version_id(V1) && is_version_id(V2));
        for id in [
            "",
            "../a",
            "a",
            "-1",
            "1/2",
            "1.json",
            "1 ",
            &"1".repeat(41),
        ] {
            assert!(!is_version_id(id), "{id:?}");
        }
    }
}

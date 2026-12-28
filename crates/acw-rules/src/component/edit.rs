//! Adding and editing components (F-402): what the user can change, and
//! which values keep their sources.
//!
//! The window sends a [`Draft`]: the whole spec without its id and its
//! sources. The rules engine, not the window, decides what still cites a
//! source, as for materials ([`crate::edit`]). A group of values keeps its
//! sources only while its values are the published ones and the maker and
//! the model are those of the component that cites them. So a copy under
//! another name cites nothing: it is another product, and nobody published
//! its sizes.
//!
//! Whether a group is measured is the user's to say, and a measured size
//! that is the published one keeps its source as well: the user confirmed
//! it.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::link::{Eyes, Rod, Span};
use super::{
    Bearings, Bore, Boss, Category, Component, Electrical, Envelope, Feature, Flange, Hex, KeepOut,
    Mass, Mount, Price, Rim, SCHEMA_VERSION, Shaft,
};
use crate::error::Error;

/// Everything the user can set: the spec without its id and its sources.
/// What a group cites is not the window's to say, so [`edited`] never
/// reads a draft's `cite`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Draft {
    #[serde(default)]
    pub maker: String,
    pub model: String,
    pub category: Category,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub license: Option<String>,
    #[serde(default)]
    pub unknown: BTreeSet<Feature>,
    pub envelope: Envelope,
    #[serde(default)]
    pub flange: Option<Flange>,
    #[serde(default)]
    pub boss: Option<Boss>,
    #[serde(default)]
    pub shaft: Option<Shaft>,
    #[serde(default)]
    pub bore: Option<Bore>,
    #[serde(default)]
    pub rim: Option<Rim>,
    #[serde(default)]
    pub hex: Option<Hex>,
    #[serde(default)]
    pub bearings: Option<Bearings>,
    #[serde(default)]
    pub span: Option<Span>,
    #[serde(default)]
    pub eyes: Option<Eyes>,
    #[serde(default)]
    pub rod: Option<Rod>,
    #[serde(default)]
    pub mount: Option<Mount>,
    #[serde(default)]
    pub keep_out: Option<KeepOut>,
    #[serde(default)]
    pub mass: Option<Mass>,
    #[serde(default)]
    pub electrical: Option<Electrical>,
    #[serde(default)]
    pub price: Option<Price>,
}

impl Draft {
    /// The name the component will show.
    pub fn title(&self) -> String {
        format!("{} {}", self.maker.trim(), self.model.trim())
            .trim()
            .to_string()
    }
}

/// A group of values that says what it cites.
trait Group: Clone + PartialEq {
    fn cite(&mut self) -> &mut Vec<String>;
    fn measured(&mut self) -> &mut bool;

    /// The group's values alone.
    fn bare(&self) -> Self {
        let mut bare = self.clone();
        bare.cite().clear();
        *bare.measured() = false;
        bare
    }
}

macro_rules! groups {
    ($($group:ty),+) => {
        $(impl Group for $group {
            fn cite(&mut self) -> &mut Vec<String> {
                &mut self.cite
            }
            fn measured(&mut self) -> &mut bool {
                &mut self.measured
            }
        })+
    };
}

groups!(
    Envelope, Flange, Boss, Shaft, Bore, Rim, Hex, Bearings, Span, Eyes, Rod, Mount, KeepOut, Mass,
    Electrical
);

/// `group` with the sources of the first of `from` that has the same
/// values and cites any. What the draft says it cites does not count.
fn sourced<G: Group>(group: G, from: &[&Component], of: fn(&Component) -> Option<&G>) -> G {
    let mut group = group;
    group.cite().clear();
    let bare = group.bare();
    let cite = from
        .iter()
        .filter_map(|c| of(c))
        .filter(|was| was.bare() == bare)
        .map(|was| was.clone().cite().clone())
        .find(|cite| !cite.is_empty());
    *group.cite() = cite.unwrap_or_default();
    group
}

/// The component `id` with the user's `draft`, checked. `current` is the
/// component as it was, if there is one, and `builtin` the built-in one
/// with this id: a size set back to the published one cites its source
/// again. Text loses the spaces around it, and an empty note or license
/// goes.
pub fn edited(
    id: String,
    current: Option<&Component>,
    builtin: Option<&Component>,
    draft: Draft,
) -> Result<Component, Error> {
    let maker = draft.maker.trim().to_string();
    let model = draft.model.trim().to_string();
    let same: Vec<&Component> = current
        .into_iter()
        .chain(builtin)
        .filter(|c| c.maker == maker && c.model == model)
        .collect();
    let from = same.as_slice();
    let text = |text: Option<String>| text.map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
    let mut component = Component {
        schema_version: SCHEMA_VERSION,
        id,
        maker,
        model,
        category: draft.category,
        note: text(draft.note),
        license: text(draft.license),
        unknown: draft.unknown,
        envelope: sourced(draft.envelope, from, |c| Some(&c.envelope)),
        flange: draft
            .flange
            .map(|g| sourced(g, from, |c| c.flange.as_ref())),
        boss: draft.boss.map(|g| sourced(g, from, |c| c.boss.as_ref())),
        shaft: draft.shaft.map(|g| sourced(g, from, |c| c.shaft.as_ref())),
        bore: draft.bore.map(|g| sourced(g, from, |c| c.bore.as_ref())),
        rim: draft.rim.map(|g| sourced(g, from, |c| c.rim.as_ref())),
        hex: draft.hex.map(|g| sourced(g, from, |c| c.hex.as_ref())),
        bearings: draft
            .bearings
            .map(|g| sourced(g, from, |c| c.bearings.as_ref())),
        span: draft.span.map(|g| sourced(g, from, |c| c.span.as_ref())),
        eyes: draft.eyes.map(|g| sourced(g, from, |c| c.eyes.as_ref())),
        rod: draft.rod.map(|g| sourced(g, from, |c| c.rod.as_ref())),
        mount: draft.mount.map(|g| sourced(g, from, |c| c.mount.as_ref())),
        keep_out: draft
            .keep_out
            .map(|g| sourced(g, from, |c| c.keep_out.as_ref())),
        mass: draft.mass.map(|g| sourced(g, from, |c| c.mass.as_ref())),
        electrical: draft
            .electrical
            .map(|g| sourced(g, from, |c| c.electrical.as_ref())),
        price: draft.price,
        sources: BTreeMap::new(),
    };
    component.sources = component
        .provenance()
        .into_iter()
        .flat_map(|(_, _, cite)| cite)
        .filter_map(|key| {
            from.iter()
                .find_map(|c| c.sources.get(key))
                .map(|source| (key.clone(), source.clone()))
        })
        .collect();
    component.validate_edited()?;
    Ok(component)
}

/// A new id for a component the user adds, made from its name as a
/// material's is ([`crate::edit::new_id`]).
pub fn new_id(title: &str, taken: impl Fn(&str) -> bool) -> String {
    crate::edit::new_id_or(title, "component", taken)
}

impl Component {
    /// The spec as the user can set it.
    pub fn draft(&self) -> Draft {
        Draft {
            maker: self.maker.clone(),
            model: self.model.clone(),
            category: self.category,
            note: self.note.clone(),
            license: self.license.clone(),
            unknown: self.unknown.clone(),
            envelope: self.envelope.clone(),
            flange: self.flange.clone(),
            boss: self.boss.clone(),
            shaft: self.shaft.clone(),
            bore: self.bore.clone(),
            rim: self.rim.clone(),
            hex: self.hex.clone(),
            bearings: self.bearings.clone(),
            span: self.span.clone(),
            eyes: self.eyes.clone(),
            rod: self.rod.clone(),
            mount: self.mount.clone(),
            keep_out: self.keep_out.clone(),
            mass: self.mass.clone(),
            electrical: self.electrical.clone(),
            price: self.price.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::component::builtin_component;

    const MOTOR: &str = "hobbywing-quicrun-3652sl-g2";

    fn motor() -> Component {
        builtin_component(MOTOR).unwrap().unwrap()
    }

    fn save(current: &Component, draft: Draft) -> Component {
        edited(MOTOR.into(), Some(current), Some(&motor()), draft).unwrap()
    }

    #[test]
    fn an_unchanged_draft_keeps_every_source() {
        assert_eq!(save(&motor(), motor().draft()), motor());
    }

    #[test]
    fn a_changed_size_cites_nothing_and_comes_back_with_its_source() {
        let mut draft = motor().draft();
        draft.envelope.length_mm = 53.1;
        let changed = save(&motor(), draft);
        assert!(changed.envelope.cite.is_empty());
        assert_eq!(changed.mount, motor().mount, "the others keep theirs");
        let mut draft = changed.draft();
        draft.envelope.length_mm = 52.0;
        assert_eq!(save(&changed, draft), motor());
    }

    #[test]
    fn a_draft_cannot_say_what_it_cites() {
        let mut draft = motor().draft();
        draft.envelope.length_mm = 53.1;
        draft.envelope.cite = vec!["manual".into()];
        draft.shaft.as_mut().unwrap().cite = vec!["nowhere".into()];
        let saved = save(&motor(), draft);
        assert!(saved.envelope.cite.is_empty());
        assert_eq!(saved.shaft, motor().shaft);
    }

    /// The user confirmed the published size on the real motor: it is
    /// measured, and still cites the manual.
    #[test]
    fn a_confirmed_size_keeps_its_source() {
        let mut draft = motor().draft();
        draft.mount.as_mut().unwrap().measured = true;
        let saved = save(&motor(), draft);
        let mount = saved.mount.as_ref().unwrap();
        assert!(mount.measured);
        assert_eq!(mount.cite, ["manual"]);
        // The user takes the mark back.
        let mut draft = saved.draft();
        draft.mount.as_mut().unwrap().measured = false;
        assert_eq!(save(&saved, draft), motor());
    }

    #[test]
    fn another_product_cites_nothing() {
        for rename in [
            (|d: &mut Draft| d.model = "3652SL clone".into()) as fn(&mut Draft),
            |d| d.maker = "Nobody".into(),
        ] {
            let mut draft = motor().draft();
            rename(&mut draft);
            let copy = edited("user-copy".into(), Some(&motor()), None, draft).unwrap();
            assert!(copy.sources.is_empty());
            assert!(copy.envelope.cite.is_empty());
            assert!(copy.mass.unwrap().cite.is_empty());
        }
    }

    #[test]
    fn text_is_trimmed_and_empty_text_goes() {
        let mut draft = motor().draft();
        draft.maker = " Hobbywing ".into();
        draft.note = Some("  ".into());
        draft.license = Some(" Mine ".into());
        let saved = save(&motor(), draft);
        assert_eq!(saved.maker, "Hobbywing");
        assert_eq!(saved.note, None);
        assert_eq!(saved.license.as_deref(), Some("Mine"));
        assert_eq!(saved.envelope.cite, ["manual"], "the same product");
    }

    #[test]
    fn a_broken_draft_is_refused_with_the_reason() {
        let mut draft = motor().draft();
        draft.envelope.diameter_mm = Some(0.0);
        let err = edited(MOTOR.into(), Some(&motor()), None, draft).unwrap_err();
        assert_eq!(
            err.to_string(),
            "component hobbywing-quicrun-3652sl-g2: envelope.diameter_mm 0 must be a number \
             above zero"
        );
    }

    #[test]
    fn a_new_component_gets_an_id_from_its_name() {
        let mut draft = motor().draft();
        draft.maker = String::new();
        draft.model = "Größer Motor 28".into();
        assert_eq!(draft.title(), "Größer Motor 28");
        assert_eq!(new_id(&draft.title(), |_| false), "user-groesser-motor-28");
        assert_eq!(new_id("日本", |_| false), "user-component");
    }
}
